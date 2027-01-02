import {test,expect,type Page} from '@playwright/test';
test.use({storageState:{cookies:[],origins:[]}});
// The main path of the app: paste text, press one button, hear it from top to bottom, save it as one file. Tauri is mocked by a small store that behaves like the
// real one where it matters here: jobs run one after another, a finished one adds a take to the saved project, and only a segment's first take is selected by it.
const wav=(ms:number)=>{const rate=8000,n=Math.round(rate*ms/1000),b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);return b;};
type Options={voice?:boolean;jobMs?:number;fail?:string;askMs?:number;full?:number;file?:string;oldFont?:boolean;len?:number;coming?:{ms:number;every:number;whole?:boolean}[];lead?:number}; // `lead`: silence at the start of a take, trimmed as the store does it. // `coming`: what is heard of the first takes while they are made, in bits of `ms` sent `every` so many ms; not `whole`: it never ends. `full`: so many jobs can be stored before the disk is full
const mock=({voice=true,jobMs=60,fail,askMs=0,full=Infinity,file='C:/sách/Bến sông.epub',oldFont=false,len=300,coming=[],lead=0}:Options)=>{
 const callbacks:any[]=[],w=window as any;w.isTauri=true;w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 const now=()=>new Date().toISOString(),copy=(v:any)=>JSON.parse(JSON.stringify(v)),stored=JSON.parse(sessionStorage.getItem('store')??'{}'),projects:any[]=stored.projects??[],jobs:any[]=stored.jobs??[],played:string[]=[];addEventListener('pagehide',()=>sessionStorage.setItem('store',JSON.stringify({projects,jobs}))); // what is stored outlives a restart of the app
 const model=(id:string,engine:string,installed:boolean)=>({id,name:id,engine,installed,revision:'r',license:'MIT',description:'',kind:'model'}),models=[model('vieneu-v3','tts',voice),model('whisper-small','stt',false),model('whisper-turbo','stt',false)];
 w.db={projects,jobs,models,played,from:[] as number[],saved:null as string|null,asked:[] as string[]};
 const play=AudioBufferSourceNode.prototype.start;AudioBufferSourceNode.prototype.start=function(...at:any[]){w.db.from.push(Math.round((at[1]??0)*1000));played.push(`j${Math.round((this.buffer!.duration*1000-len)/10)}`);return play.apply(this,at as any);}; // job n makes a take of 300+10n ms, so its length says which one sounds
 // As the host: a bit of silence as a WAV, and an empty one once the take is in the store.
 const sound=(ms:number)=>{const n=Math.round(48*ms),d=new DataView(new ArrayBuffer(44+n*2)),s=(at:number,t:string)=>[...t].forEach((c,i)=>d.setUint8(at+i,c.charCodeAt(0)));s(0,'RIFF');d.setUint32(4,36+n*2,true);s(8,'WAVEfmt ');d.setUint32(16,16,true);d.setUint16(20,1,true);d.setUint16(22,1,true);d.setUint32(24,48000,true);d.setUint32(28,96000,true);d.setUint16(32,2,true);d.setUint16(34,16,true);s(36,'data');d.setUint32(40,n*2,true);return d.buffer;};
 const hear=(jobId:string,to:number)=>{const j=jobs.find(x=>x.id===jobId),plan=coming[Number(jobId.slice(1))-1];w.db.asked.push(jobId);if(!['queued','running'].includes(j.status))return false;if(!plan)return true;
  let index=0;const t=setInterval(()=>{const over=j.status==='succeeded';if(!over&&j.status==='running')callbacks[to]({index:index++,message:sound(plan.ms)});if(over){clearInterval(t);if(plan.whole!==false)callbacks[to]({index:index++,message:new ArrayBuffer(0)});}},plan.every);return true;};
 const pump=()=>{const j=jobs.findLast(x=>x.status==='queued'); // the oldest first, as the store does
  if(!j||jobs.some(x=>x.status==='running'))return;j.status='running';setTimeout(()=>{if(j.status!=='running')return pump();
  if(j.kind==='tts'){if(fail&&j.payload.text.includes(fail)||!/[\p{L}\p{N}]/u.test(j.payload.text.replace(/\[nghỉ[^\]]*\]/g,''))){j.status='failed';j.error='INVALID_AUDIO';}
   else{j.status='succeeded';const p=projects.find(x=>x.id===j.project_id),s=p.segments.find((x:any)=>x.id===j.payload.segment_id),t={id:`take-${j.id}`,asset_id:`a-${j.id}`,path:`/tone-${j.id}.wav`,duration_ms:len+10*Number(j.id.slice(1)),sample_rate:8000,created_at:now()};
    j.result={asset_id:t.asset_id};if(s){s.takes.push(t);if(!s.selected_take_id)s.trim_start_ms=lead;s.selected_take_id??=t.id;p.revision++;}}}
  else if(j.kind==='model_download'){models.find(m=>m.id===j.payload.model_id)!.installed=true;j.status='succeeded';j.result={};}
  else{j.status='succeeded';j.result={asset_id:'mix',path:'/mix.mp3'};}
  j.updated_at=now();pump();},jobMs);};
 const add=(kind:string,project_id:string|null,payload:any)=>{const j={id:`j${jobs.length+1}`,kind,project_id,payload,status:'queued',progress:0,error:null,result:null,created_at:now(),updated_at:now()};jobs.unshift(j);pump();return copy(j);};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(cb:any)=>callbacks.push(cb)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':return copy(projects.map(({id,name,updated_at,revision})=>({id,name,updated_at,revision})));
   case 'create_project':{const p={id:`p${projects.length+1}`,name:args.name,updated_at:now(),revision:1,segments:[],transcript:[],dictionary:{},source_asset_id:null};projects.unshift(p);return copy(p);}
   case 'load_project':return copy(projects.find(p=>p.id===args.id));
   case 'save_project':{const p=copy(args.project),old=projects.find(x=>x.id===p.id);for(const s of p.segments){const was=old.segments.find((x:any)=>x.id===s.id);if(was){for(const t of was.takes)if(!s.takes.some((x:any)=>x.id===t.id))s.takes.push(t);s.selected_take_id??=was.selected_take_id;}}p.revision=old.revision+1;p.updated_at=now();projects[projects.indexOf(old)]=p;return copy(p);}
   case 'enqueue_job':if(askMs)await new Promise(r=>setTimeout(r,askMs));if(jobs.length>=full)throw 'DISK_FULL';return add(args.kind,args.projectId,args.payload);case 'cancel_job':jobs.find(j=>j.id===args.id).status='cancelled';return null;case 'download_model':return add('model_download',null,{model_id:args.id});
   case 'list_jobs':return copy(jobs);case 'list_voices':return ['Trúc Ly','Bình An'].map(name=>({id:name,name,kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:name}));
   case 'list_models':return copy(models);case 'get_settings':return {dictionary:{}};case 'get_asset':return {id:args.id,path:'/mix.mp3',duration_ms:1000,name:'mix.mp3'};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'plugin:dialog|open':return [file];case 'read_text_file':{const text='# Chương 1\nLan nói: Đi thôi.\nMinh đáp: Ừ.\n# Chương 2\nHết.';return oldFont?{text,old_font:true}:text;}
   case 'plugin:dialog|save':return 'C:/ra/'+args.options.defaultPath;case 'export_asset':w.db.saved=args.path;return null;
   case 'hear_take':return hear(args.jobId,args.onAudio.id);
   default:return null;}}};
};
test.describe.configure({mode:'parallel'});
const start=async(page:Page,options:Options={})=>{await page.route('**/*.wav',r=>r.fulfill({body:wav((options.len??300)+10*Number(/tone-j(\d+)/.exec(r.request().url())![1])),contentType:'audio/wav'}));await page.addInitScript(mock,options);await page.goto('/');};
const db=<T,>(page:Page,pick:(d:any)=>T)=>page.evaluate(`(${pick})(window.db)`) as Promise<T>;
const box=(page:Page)=>page.getByRole('textbox',{name:'Nội dung cần đọc'}),row=(page:Page,n:number)=>page.locator('article.segment').nth(n-1);
const TEXT='Câu thứ nhất của bài.\n\nCâu thứ hai của bài.\n\nCâu thứ ba của bài.';

test('pasting text and pressing Đọc makes the audio and plays every part in order without another click',async({page})=>{
 await start(page);await expect(page.getByRole('button',{name:'Đọc',exact:true}).last()).toBeDisabled();
 await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect(page.locator('article.segment')).toHaveCount(3);
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(3);
 expect(await db(page,d=>d.played)).toEqual(['j1','j2','j3']);
 await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Nghe');
 await expect(row(page,1)).toHaveClass(/selected/); // back where it started, so the next press reads it again
 expect(await db(page,d=>d.jobs.length),'nothing is made twice').toBe(3);
});

// What is heard of a take while it is made has lengths of its own: 100 ms a bit here, which no take has.
test('a part is heard while it is made, and the next one follows without hearing anything twice',async({page})=>{
 await start(page,{jobMs:1500,coming:[{ms:100,every:80}]});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.length)).toBeGreaterThan(1);expect(await db(page,d=>d.jobs.find((j:any)=>j.id==='j1').status)).toBe('running');
 await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Dừng');await expect(page.getByText('Đang đọc…')).toBeVisible();await expect(page.getByText('Đang tạo giọng…')).toHaveCount(0);
 await expect.poll(()=>db(page,d=>d.played.filter((p:string)=>p!=='j-20')),{timeout:15000}).toEqual(['j2','j3']);await expect(row(page,1)).toHaveClass(/selected/);expect(await db(page,d=>d.asked.slice(0,1))).toEqual(['j1']);
});
test('a take whose sound runs out before its end goes on from there once it is made',async({page})=>{
 await start(page,{jobMs:900,len:2000,coming:[{ms:400,every:300,whole:false}]});await box(page).fill('Chỉ một câu thôi.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.includes('j1'))).toBe(true);const from=await db(page,d=>d.from[d.played.indexOf('j1')]);expect(from).toBeGreaterThanOrEqual(300);expect(from).toBeLessThan(1400);
});
test('a take with silence cut off at its start goes on where its sound ran out, and the part after it begins at its beginning',async({page})=>{
 await start(page,{jobMs:900,len:2000,lead:300,coming:[{ms:200,every:300,whole:false}]});await box(page).fill('Chỉ một câu thôi.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.includes('j1')),{timeout:15000}).toBe(true);const [bits,from]=await db(page,d=>[d.played.indexOf('j1'),d.from[d.played.indexOf('j1')]]);expect(from,'in the file, as `start` gets it').toBe(Math.max(300,200*bits-100));
});
test('a sound that runs out just before its end leaves the next part whole',async({page})=>{
 await start(page,{jobMs:900,len:2000,coming:[{ms:200,every:300}]});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.includes('j2')),{timeout:15000}).toBe(true);expect(await db(page,d=>d.from[d.played.indexOf('j2')])).toBe(0);
});
test('a stop while a take is heard that is still being made is a stop, and another press reads on',async({page})=>{
 await start(page,{jobMs:1500,coming:[{ms:100,every:80}]});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect(page.getByText('Đang đọc…')).toBeVisible();await page.locator('.play-button').click();await expect(page.locator('.play-button')).toHaveAttribute('aria-label',/^Nghe/);
 await page.waitForTimeout(300);const heard=await db(page,d=>d.played.length);await page.waitForTimeout(300);expect(await db(page,d=>d.played.length)).toBe(heard);
 await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played.length)).toBeGreaterThan(heard);await expect.poll(()=>db(page,d=>d.asked.length)).toBeGreaterThan(1);
});
test('reading from another place gives up what the older reading still waited for',async({page})=>{
 await start(page,{jobMs:400});await box(page).fill(Array.from({length:30},(_,i)=>`Câu số ${i+1} của bài đọc.`).join('\n\n'));await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.jobs.length)).toBe(8);await row(page,20).getByRole('button',{name:/^Nghe/}).click();
 await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='cancelled').length)).toBeGreaterThan(5);await expect.poll(()=>db(page,d=>d.played.find((id:string)=>+id.slice(1)>8))).toBe('j9'); // the first it plays: a slow computer may be parts further by now
});
test('the parts after the one being heard are made ahead, eight at a time',async({page})=>{
 await start(page,{jobMs:300});await box(page).fill(Array.from({length:14},(_,i)=>`Câu số ${i+1} của một bài dài.`).join('\n\n'));await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.jobs.length)).toBe(8);
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBeGreaterThan(1);await expect.poll(()=>db(page,d=>d.jobs.length)).toBeGreaterThan(8);
 await page.locator('.play-button').click();const asked=await db(page,d=>d.jobs.length);await page.waitForTimeout(900);
 expect(await db(page,d=>d.jobs.length),'stopping asks for nothing more').toBe(asked);
});

test('without the voice pack the same button gets it, then reads',async({page})=>{
 await start(page,{voice:false});await box(page).fill('Một câu ngắn.');await page.getByRole('button',{name:/^Tải giọng rồi đọc/}).click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);
 expect(await db(page,d=>[...d.jobs].reverse().map((j:any)=>j.kind))).toEqual(['model_download','tts']);
});

test('changed text is read as it is now, not as it was',async({page})=>{
 await start(page);await box(page).fill('Câu cũ của bài.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Nghe');
 await row(page,1).getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Câu mới của bài.');await page.locator('.play-button').click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(2);
 expect(await db(page,d=>[...d.jobs].reverse().map((j:any)=>j.payload.text))).toEqual(['Câu cũ của bài.','Câu mới của bài.']);expect(await db(page,d=>d.played[1])).toBe('j2');
 await expect.poll(()=>db(page,d=>d.projects[0].segments[0].selected_take_id)).toBe('take-j2');
});

test('turning the reading of English words on or off does not make the audio again',async({page})=>{
 await page.addInitScript(()=>localStorage.setItem('thanh-am-codeswitch','1'));
 await start(page);await read(page,'Gửi file qua Facebook nhé.');await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await idle(page);
 expect(await db(page,d=>d.jobs[0].payload.text)).toContain('<en>');
 await page.getByRole('button',{name:'Chỉnh',exact:true}).click();await page.getByRole('checkbox',{name:'Đọc từ tiếng Anh'}).uncheck();
 await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played),{timeout:15000}).toEqual(['j1','j1']);await idle(page);expect(await db(page,d=>d.jobs.length)).toBe(1);
});
test('a changed pause is heard too, although the words are the same',async({page})=>{
 await start(page);await read(page,'Câu một. [nghỉ 0.5s] Câu hai.');await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await idle(page);
 await row(page,1).getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Câu một. [nghỉ 2s] Câu hai.');await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played),{timeout:15000}).toEqual(['j1','j2']);await idle(page);
 await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played)).toEqual(['j1','j2','j2']);expect(await db(page,d=>d.jobs.length),'nothing else is made').toBe(2);
});

test('a new project starts with the voice picked last',async({page})=>{
 await start(page);await box(page).fill('Câu của bài một.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);
 await page.locator('.voice-chip').click();const picker=page.getByRole('dialog');await picker.getByRole('button',{name:/Bình An/}).click();await picker.getByRole('button',{name:'Xong'}).click();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.getByRole('button',{name:'Dự án mới'}).click();
 await box(page).fill('Câu của bài hai.');await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.kind==='tts').at(0).payload)).toMatchObject({text:'Câu của bài hai.',voice_id:'Bình An'});
});

test('a cast is read by parts, each part in a voice of its own, and can be read as plain text instead',async({page})=>{
 await start(page);await box(page).fill('Mai: Chào anh.\nNam: Chào em.');const parts=page.getByLabel('Đọc theo vai, không đọc tên ở đầu dòng');await expect(parts).toBeChecked();await expect(page.locator('.composer-foot')).toContainText('2 đoạn · 2 nhân vật');
 await parts.uncheck();await expect(page.locator('.composer-foot')).toContainText('2 đoạn');await expect(page.locator('.composer-foot')).not.toContainText('nhân vật');await parts.check();
 await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(2);
 expect(await db(page,d=>[...d.jobs].reverse().map((j:any)=>[j.payload.text,j.payload.voice_id]))).toEqual([['Chào anh.',null],['Chào em.','Trúc Ly']]);
});

test('a book opens with its chapters, and what people say in it is not taken for a cast',async({page})=>{
 await start(page);await page.getByRole('button',{name:'Mở tệp chữ'}).click();await expect(page.locator('article.segment')).toHaveCount(5);
 await expect(page.getByRole('main').getByText('Đã mở sách, 2 chương. Khi lưu, chọn định dạng M4B để có sách nói chia chương.')).toBeVisible();await expect(page.locator('.chapter-map button')).toHaveText([/^Chương 1/,/^Chương 2/]);
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 2',exact:true})).toHaveValue('Lan nói: Đi thôi.');await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue('Bến sông');
});
for(const [ext,kind] of [['docx','Word'],['pdf','PDF']])test(`a ${kind} file with chapters says how many it has`,async({page})=>{
 await start(page,{file:`C:/sách/Bến sông.${ext}`});await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(page.getByRole('main').getByText(`Đã mở tệp ${kind}, 2 chương. Khi lưu, chọn định dạng M4B để có sách nói chia chương.`)).toBeVisible();await expect(page.locator('.chapter-map button')).toHaveText([/^Chương 1/,/^Chương 2/]);
});
test('a file typed for old fonts opens as any other and says it was converted',async({page})=>{
 await start(page,{file:'C:/sách/Bến sông.docx',oldFont:true});await page.getByRole('button',{name:'Mở tệp chữ'}).click();
 await expect(page.getByRole('main').getByText('Đã mở tệp Word, 2 chương. Khi lưu, chọn định dạng M4B để có sách nói chia chương. Tệp dùng phông chữ cũ (.VnTime hoặc VNI) nên Vang đã chuyển lại cho đúng chữ.')).toBeVisible();await expect(page.locator('.chapter-map button')).toHaveText([/^Chương 1/,/^Chương 2/]);
});
for(const [was,shown] of [['Dự án mới','Bến sông'],['Truyện của tôi','Truyện của tôi']])test(`a file added to the project "${was}" leaves it named "${shown}"`,async({page})=>{
 await page.addInitScript(name=>{if(!sessionStorage.getItem('store'))sessionStorage.setItem('store',JSON.stringify({projects:[{id:'p1',name,updated_at:new Date().toISOString(),revision:1,segments:[{id:'s1',speaker:'Người dẫn',text:'Có sẵn.',voice_id:'Trúc Ly',speed:1,gap_ms:250,chapter:'Cũ',takes:[],selected_take_id:null}],transcript:[],dictionary:{},source_asset_id:null}]}));},was);
 await start(page);await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue(was);
 await page.getByRole('button',{name:'Mở tệp chữ'}).click();await expect(page.getByRole('main').getByText('Đã mở sách, 2 chương.')).toBeVisible(); // not the chapter that was there before
 await expect(page.getByRole('textbox',{name:'Tên dự án'})).toHaveValue(shown);await expect.poll(()=>db(page,d=>d.projects[0].name)).toBe(shown);
});

test('Lưu asks where first, makes what is missing, then writes one file',async({page})=>{
 await start(page);await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect(page.locator('article.segment')).toHaveCount(3);await page.locator('.play-button').click();
 await page.locator('.audio-dock').getByRole('button',{name:'Lưu âm thanh'}).click();
 await expect.poll(()=>db(page,d=>d.saved),{timeout:15000}).toBe('C:/ra/Câu thứ nhất của bài.mp3');
 const render=await db(page,d=>d.jobs.find((j:any)=>j.kind==='render').payload.segments.length);expect(render).toBe(3);
});

test('a part that cannot be made stops the reading and says which one and why',async({page})=>{
 await start(page,{fail:'hai'});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect(page.getByRole('alert')).toContainText('Đoạn 2 chưa đọc được: Đoạn này đọc ra toàn im lặng.',{timeout:15000});
 await expect(page.locator('.play-button')).toHaveAttribute('aria-label','Nghe');expect(await db(page,d=>d.played.length)).toBe(1);
});

const read=async(page:Page,text:string)=>{await box(page).fill(text);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();};
const idle=(page:Page)=>expect(page.locator('.play-button')).toHaveAttribute('aria-label','Nghe');
const openFromLibrary=async(page:Page,name:RegExp)=>{await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.getByRole('button',{name}).first().click();};
/** Another project in the store, with one part and no audio. */
const other=(page:Page)=>page.evaluate(()=>{(window as any).db.projects.push({id:'pB',name:'Bài khác',updated_at:new Date().toISOString(),revision:1,segments:[{id:'sB',speaker:'Người dẫn',text:'Chữ của bài khác.',normalized_text:'',voice_id:null,speed:1,gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0}],transcript:[],dictionary:{},source_asset_id:null});});

test('an older take the user went back to is still the one read after a restart',async({page})=>{
 await start(page);await read(page,'Câu cũ của bài.');await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await idle(page);
 await row(page,1).getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Câu mới của bài.');await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(2);await idle(page);
 await page.locator('.take-pick').first().click();await page.getByRole('button',{name:'Dùng bản này'}).click();await expect.poll(()=>db(page,d=>d.projects[0].segments[0].selected_take_id)).toBe('take-j1');
 await page.reload();await openFromLibrary(page,/Câu cũ của bài/);await expect(page.locator('article.segment')).toHaveCount(1);await page.locator('.play-button').click();
 await expect.poll(()=>db(page,d=>d.played)).toEqual(['j1']);await idle(page);expect(await db(page,d=>d.jobs.length),'nothing is made again').toBe(2);
});

test('opening another project while a save waits gives the save up and says so',async({page})=>{
 await start(page,{jobMs:700});await other(page);await read(page,TEXT);await expect(page.locator('article.segment')).toHaveCount(3);
 const save=page.locator('.export-controls button').first();await save.click();await expect(save).toHaveAccessibleName('Thôi lưu');await expect(save,'the button keeps focus when it changes its name').toBeFocused();
 await openFromLibrary(page,/Bài khác/);await expect(page.getByRole('main').getByText('Đã thôi lưu âm thanh của dự án trước.')).toBeVisible();await expect(save).toHaveAccessibleName('Lưu âm thanh');
 expect(await db(page,d=>d.saved)).toBeNull();
});

test('a segment of marks alone is passed by when reading and saving',async({page})=>{
 await start(page);await read(page,'Câu một.');await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await idle(page);
 for(const [n,text] of [[2,'❦'],[3,'<br>'],[4,'[nghỉ 1s]'],[5,'Câu ba.']] as const){await page.getByRole('button',{name:'Thêm đoạn'}).click();await row(page,n).getByRole('textbox',{name:`Nội dung đoạn ${n}`}).fill(text);}
 await row(page,1).getByRole('textbox',{name:'Nội dung đoạn 1'}).click();await page.locator('.play-button').click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(3);await idle(page);
 await page.getByRole('button',{name:'Lưu âm thanh'}).click();await expect.poll(()=>db(page,d=>d.saved),{timeout:15000}).not.toBeNull();
 expect(await db(page,d=>[...d.jobs].reverse().map((j:any)=>j.kind==='tts'?j.payload.text:j.kind))).toEqual(['Câu một.','Câu ba.','render']);await expect(page.getByRole('alert')).toHaveCount(0);
});

const LONG=Array.from({length:20},(_,i)=>`Câu số ${i+1} của một bài dài.`).join('\n\n');
test('giving up a save takes back the audio nobody has started to make',async({page})=>{
 await start(page,{jobMs:700});await read(page,LONG);await page.locator('.play-button').click();await page.getByRole('button',{name:'Lưu âm thanh'}).click();await expect.poll(()=>db(page,d=>d.jobs.length)).toBe(20);
 await page.getByRole('button',{name:'Thôi lưu'}).click();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='queued').length)).toBe(0);
 await expect.poll(()=>db(page,d=>d.jobs.some((j:any)=>j.status==='running'))).toBe(false);expect(await db(page,d=>d.jobs.filter((j:any)=>j.status==='cancelled').length)).toBeGreaterThan(9);await expect(page.getByRole('alert')).toHaveCount(0);
 await page.getByRole('button',{name:'Lưu âm thanh'}).click();await expect(page.getByRole('button',{name:'Thôi lưu'})).toBeVisible();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='queued').length),'the next save asks for them again').toBeGreaterThan(9);
});

test('a save that cannot ask for everything takes back what it asked for',async({page})=>{
 await start(page,{jobMs:700,full:14});await read(page,LONG);await page.locator('.play-button').click();await page.getByRole('button',{name:'Lưu âm thanh'}).click();await expect(page.getByRole('alert')).toBeVisible();
 await expect(page.getByRole('button',{name:'Lưu âm thanh'})).toBeVisible();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='queued').length)).toBe(0);
});

test('words changed while a save is still asking are asked for once, as they are now',async({page})=>{
 await start(page,{askMs:300});await read(page,LONG);await page.locator('.play-button').click();await page.getByRole('button',{name:'Lưu âm thanh'}).click();await expect(page.getByRole('button',{name:'Thôi lưu'})).toBeVisible();
 await row(page,20).getByRole('textbox',{name:'Nội dung đoạn 20'}).fill('Câu cuối đã đổi.');await expect.poll(()=>db(page,d=>d.saved),{timeout:30000}).not.toBeNull();
 const texts=await db(page,d=>d.jobs.map((j:any)=>j.payload.text));expect(texts.filter((t:string)=>t==='Câu cuối đã đổi.')).toHaveLength(1);expect(texts).not.toContain('Câu số 20 của một bài dài.');
});

test('a new project gives up a waiting save too',async({page})=>{
 await start(page,{jobMs:700});await read(page,TEXT);await page.locator('.export-controls button').first().click();await expect(page.getByRole('button',{name:'Thôi lưu'})).toBeVisible();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.getByRole('button',{name:'Dự án mới'}).click();await expect(page.getByRole('main').getByText('Đã thôi lưu âm thanh của dự án trước.')).toBeVisible();
});

test('another voice does not wait for the parts queued in the old one',async({page})=>{
 await start(page,{jobMs:500});await read(page,Array.from({length:14},(_,i)=>`Câu số ${i+1} của một bài dài.`).join('\n\n'));await expect.poll(()=>db(page,d=>d.jobs.length)).toBe(8);
 await page.locator('.voice-chip').click();const dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:/Bình An/}).click();await dialog.getByRole('button',{name:'Xong'}).click();
 if(await page.locator('.play-button').getAttribute('aria-label')==='Nghe')await page.locator('.play-button').click();
 await expect.poll(()=>db(page,d=>d.jobs.some((j:any)=>j.payload.voice_id==='Bình An'&&j.status==='succeeded')),{timeout:20000}).toBe(true);
 const old=await db(page,d=>d.jobs.filter((j:any)=>j.payload.voice_id!=='Bình An').map((j:any)=>j.status));expect(old.filter(s=>s==='cancelled').length,`${old}`).toBeGreaterThan(4);
});

test('jobs being queued for one project never land in the one opened meanwhile',async({page})=>{
 await start(page,{askMs:1500});await other(page);await read(page,TEXT);await expect.poll(()=>db(page,d=>d.jobs.length)).toBe(1);
 await openFromLibrary(page,/Bài khác/);await expect(page.locator('article.segment')).toHaveCount(1);await page.waitForTimeout(3500);
 expect(await db(page,d=>d.jobs.map((j:any)=>j.project_id)),'the one already on its way still belongs to the first').not.toContain('pB');
 await openFromLibrary(page,/Câu thứ nhất/);await expect(page.locator('article.segment')).toHaveCount(3);await page.locator('.play-button').click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:20000}).toBe(3); // what was not queued then is asked for now
});

test('the first download may be watched on another page, and the reading starts on coming back',async({page})=>{
 await start(page,{voice:false,jobMs:1200});await box(page).fill('Một câu ngắn.');await page.getByRole('button',{name:/^Tải giọng rồi đọc/}).click();await expect(page.locator('article.segment')).toHaveCount(1);
 await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.kind==='tts'&&j.status==='succeeded').length),{timeout:15000}).toBe(1);
 await page.waitForTimeout(900);expect(await db(page,d=>d.played.length),'nothing sounds on a page without the stop button').toBe(0);
 await page.getByRole('navigation').getByRole('button',{name:'Đọc'}).click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);
});

// Round 2.4.0: a pause is a pause, a project opens where it was left, one speed for the whole text, and how long a save still takes.
const play=(page:Page)=>page.locator('.play-button');
test('the play button goes on where the voice was stopped; a row still reads from its start',async({page})=>{
 await start(page,{len:6000});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();
 await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);await page.waitForTimeout(2200);await play(page).click();
 await expect(play(page)).toHaveAttribute('aria-label','Nghe tiếp');await expect(play(page)).toHaveAttribute('title',/^Nghe tiếp từ \d,\d giây \(Space\)$/);await expect(page.locator('.waveform .played').first()).toBeAttached();
 await play(page).click();await expect.poll(()=>db(page,d=>d.played)).toEqual(['j1','j1']);
 const [first,again]=await db(page,d=>d.from);expect(first).toBe(0);expect(again).toBeGreaterThan(1500);expect(again).toBeLessThan(5000);
 await play(page).click();await row(page,1).hover();await row(page,1).getByRole('button',{name:/^Nghe/}).first().click();await expect.poll(()=>db(page,d=>d.from.length)).toBe(3);expect((await db(page,d=>d.from))[2]).toBe(0);
});

test('a project opens at the segment that was being heard, and goes on inside it',async({page})=>{
 await start(page,{len:9000});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect(row(page,3)).toBeVisible();
 await row(page,2).click();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='succeeded').length),{timeout:15000}).toBe(3);if(await play(page).getAttribute('aria-label')==='Dừng')await play(page).click();
 const before=await db(page,d=>d.played.length);await row(page,2).click();await row(page,2).getByRole('button',{name:/^Nghe/}).first().click();await expect.poll(()=>db(page,d=>d.played.length)).toBe(before+1);await page.waitForTimeout(1900);await play(page).click();
 await page.waitForTimeout(900);await page.reload();await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').first().click();
 await expect(row(page,2)).toHaveClass(/selected/);await expect(play(page)).toHaveAttribute('aria-label','Nghe tiếp');await play(page).click();await expect.poll(()=>db(page,d=>d.from.length)).toBe(1);expect((await db(page,d=>d.from))[0]).toBeGreaterThan(1400);
});

test('the place is kept however the reading ends: another segment chosen, or the window gone without a stop',async({page})=>{
 await start(page,{len:9000});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect.poll(()=>db(page,d=>d.jobs.filter((j:any)=>j.status==='succeeded').length),{timeout:15000}).toBe(3);await play(page).click();
 const from=()=>db(page,d=>d.from),before=(await from()).length;await row(page,2).hover();await row(page,2).getByRole('button',{name:/^Nghe/}).first().click();await expect.poll(async()=>(await from()).length).toBe(before+1);await page.waitForTimeout(2000);
 await row(page,1).click();await expect(play(page)).toHaveAttribute('aria-label','Nghe');await row(page,2).click();await expect(play(page)).toHaveAttribute('aria-label','Nghe tiếp');
 await play(page).click();await expect.poll(async()=>(await from()).length).toBe(before+2);const again=(await from()).at(-1)!;expect(again).toBeGreaterThan(1500);await page.waitForTimeout(1500);
 await page.reload();await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').first().click();
 await expect(row(page,2)).toHaveClass(/selected/);await play(page).click();await expect.poll(async()=>(await from()).length).toBe(1);expect((await from())[0]).toBeGreaterThan(again);
});

test('a stop time lets the segment end, then rests at the next one',async({page})=>{
 await start(page,{len:3000});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBe(1);
 await page.keyboard.press('Control+k');await page.getByRole('combobox').fill('hen gio 15');await page.keyboard.press('Enter');
 await expect(page.getByRole('main').getByText(/^Vang sẽ dừng đọc lúc \d\d:\d\d, khi hết đoạn đang đọc\.$/)).toBeVisible();await expect(page.locator('.dock-time')).toHaveText(/^Dừng lúc \d\d:\d\d$/);await expect(page.locator('.audio-dock').getByRole('status')).toHaveText(/^Dừng lúc \d\d:\d\d$/);
 await page.evaluate(()=>{const now=Date.now;Date.now=()=>now()+16*60e3;});await expect(play(page)).toHaveAttribute('aria-label','Nghe',{timeout:10000});await expect(row(page,2)).toHaveClass(/selected/);await page.waitForTimeout(800);expect(await db(page,d=>d.played.length)).toBe(1);
 await play(page).click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:15000}).toBeGreaterThan(1);await expect(page.locator('.dock-time')).not.toHaveText(/Dừng lúc/);
});

test('a stop time that passes while the next segment is still being made stops the reading there',async({page})=>{
 await start(page,{jobMs:8000});await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect.poll(()=>db(page,d=>d.played.length),{timeout:20000}).toBe(1);await expect(row(page,2)).toHaveClass(/selected/);
 await page.keyboard.press('Control+k');await page.getByRole('combobox').fill('hen gio 15');await page.keyboard.press('Enter');await expect(page.getByRole('main').getByText(/^Vang sẽ dừng đọc lúc/)).toBeVisible();
 await page.evaluate(()=>{const now=Date.now;Date.now=()=>now()+16*60e3;});await expect(play(page)).toHaveAttribute('aria-label',/^Nghe/,{timeout:20000});await page.waitForTimeout(800);expect(await db(page,d=>d.played.length)).toBe(1);await expect(row(page,2)).toHaveClass(/selected/);
});

test('one speed for everything a speaker says is one choice and one undo',async({page})=>{
 await start(page);await box(page).fill(TEXT);await page.locator('.composer').getByRole('button',{name:'Đọc'}).click();await expect(row(page,3)).toBeVisible();await page.waitForTimeout(1500);
 await page.getByRole('button',{name:/^Đổi giọng/}).click();const speed=page.getByRole('dialog').getByRole('combobox',{name:'Tốc độ đọc'});await expect(speed).toHaveValue('1');await speed.selectOption('1.1');await page.getByRole('button',{name:'Xong',exact:true}).click();
 const speeds=()=>db(page,d=>d.projects[0].segments.map((s:any)=>s.speed??1));await expect.poll(speeds).toEqual([1.1,1.1,1.1]);
 await page.getByRole('button',{name:/^Hoàn tác/}).click();await expect.poll(speeds).toEqual([1,1,1]);
});
