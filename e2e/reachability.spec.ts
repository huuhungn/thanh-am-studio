import {test,expect} from '@playwright/test';
import type {Locator,Page} from '@playwright/test';
// Guard for "one obvious way": every control of the app and the clicks that reach it, so a control that moves away or disappears is noticed.
// 1. Reachability: every control with the clicks that reach it from its page. A click is a trusted mouse click inside the page (typing, shortcuts and native dialogs
//    do not count); the click that uses the control is at most the second one, and each page is at most 2 clicks from anywhere.
//    "Chỉnh" (the panel beside the script) counts as open here: the app remembers it. With it closed, everything in it is one click further (own test below).
//    A control that is seen on the way but has no row fails the row that saw it first. Not listed: what only an event brings (notices, a failed listening check, an update) has its own specs, and so has the open recorder,
//    whose start button is a third click on purpose: the passage to read is seen before the microphone opens (record-voice.spec.ts).
// 2. Page log: one scenario per way of changing the page in App.tsx. A MutationObserver on the top bar's aria-current records each page change and whether a trusted input preceded it.
// 3. Shortcuts, each with its effect (Ctrl+Shift+F is in topbar.spec.ts).
// Tauri is mocked as in the other desktop specs; every command is recorded in window.__calls.
test.describe.configure({mode:'parallel'});
type At='start'|'tts'|'stt'|'voices'|'projects'|'models'; // 'start' is the reading page with nothing in it yet
type Dest=Exclude<At,'start'>|'jobs'; // the queue is a drawer beside or over the page, not a page of its own
type W={models:boolean;projects:boolean;jobs:'none'|'done'|'all'};
const WORLDS={fresh:{models:false,projects:false,jobs:'none'},bare:{models:false,projects:true,jobs:'none'},studio:{models:true,projects:true,jobs:'done'},busy:{models:true,projects:true,jobs:'all'}} satisfies Record<string,W>;
type WK=keyof typeof WORLDS;
const LABEL:Record<At,string>={start:'Đọc',tts:'Đọc',stt:'Chép lời',voices:'Giọng',projects:'Thư viện',models:'Cài đặt'};

const tone=(()=>{const rate=8000,n=rate*4,b=Buffer.alloc(44+n*2);b.write('RIFF',0);b.writeUInt32LE(36+n*2,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);for(let i=0;i<n;i++)b.writeInt16LE(Math.round(Math.sin(i/rate*2*Math.PI*440)*9000),44+i*2);return b;})();
const mock=(o:W)=>{
 const w=window as any,now='2026-11-22T00:00:00Z',ipc=(v:unknown)=>JSON.parse(JSON.stringify(v));w.isTauri=true;w.__calls=[];w.__clicks=0;w.__log=[];w.__polls=0;w.__cb=0;
 // The last trusted input (a mouse click has detail > 0, a click made by Enter has 0) and every change of the page marked open in the top bar.
 let input:{kind:string;name:string;t:number}|null=null,last='';
 const nameOf=(t:EventTarget|null)=>{const e=(t as Element|null)?.closest?.('button,[role=option],a,summary,input,select,textarea');return (e?.getAttribute('aria-label')||e?.textContent||'').trim().slice(0,60);};
 for(const type of ['click','keydown','change'])addEventListener(type,e=>{if(!e.isTrusted)return;if(type==='click'&&(e as MouseEvent).detail>0)w.__clicks++;input={kind:type,name:type==='keydown'?(e as KeyboardEvent).key:nameOf(e.target),t:performance.now()};},true);
 w.__page=()=>{const e=document.querySelector('.topbar [aria-current=page]');return (e?.getAttribute('aria-label')||e?.textContent||'').trim();};
 new MutationObserver(()=>{const t=w.__page();if(t&&t!==last){w.__log.push({from:last,to:t,input:input&&performance.now()-input.t<3000?input:null});last=t;input=null;}}).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['aria-current']});
 w.__reset=()=>{input=null;w.__clicks=0;w.__log.length=0;w.__calls.length=0;}; // the scenario starts here, not at the setup clicks
 w.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
 w.__drop=(paths:string[])=>w['_'+w.__dropId]({event:'tauri://drag-drop',id:1,payload:{paths,position:{x:1,y:1}}}); // the host delivers a drop, never a DOM event
 const take=(id:string)=>({id,asset_id:'a'+id,path:`/${id}.wav`,duration_ms:4000,sample_rate:8000,created_at:now});
 const seg=(id:string,text:string,takes:any[],extra:object={})=>({id,text,normalized_text:text,voice_id:null,speaker:'Nhân vật 1',gap_ms:300,takes,selected_take_id:takes[0]?.id??null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0,...extra});
 const mk=(id:string,name:string,segments:any[],transcript:any[]=[],source:string|null=null)=>({id,name,updated_at:now,revision:1,segments,transcript,dictionary:{},source_asset_id:source});
 // p1: two segments with takes, two speakers, chapters and subtitle cues; a diarized transcript whose last row repeats the one before it (a suspect row) and a source audio.
 const store:any[]=o.projects?[mk('p1','Dự án 1',[seg('s1','Xin chào làng chài.',[take('t1'),take('t1b')],{chapter:'Chương 1',cue_start_ms:0,cue_end_ms:3000}),seg('s2','Hẹn gặp lại.',[take('t2')],{speaker:'Nhân vật 2',chapter:'Chương 2',cue_start_ms:3000,cue_end_ms:5000})],[{id:'r1',start_ms:0,end_ms:3000,text:'Chào bạn.',speaker:0},{id:'r2',start_ms:3000,end_ms:5000,text:'Xin chào, tôi là Lan.',speaker:1},{id:'r3',start_ms:5000,end_ms:7000,text:'Xin chào, tôi là Lan.',speaker:1}],'src1'),mk('p2','Dự án 2',[seg('s9','Một câu.',[take('t9')])])]:[];
 if(o.projects)store[0].dictionary={TPHCM:'thành phố Hồ Chí Minh'}; // one entry in the project dictionary, one in the app dictionary (get_settings): their delete buttons
 const job=(id:string,kind:string,status:string,extra:object={})=>({id,kind,project_id:'p1',payload:{},status,progress:status==='succeeded'?1:status==='running'?0.4:0,error:status==='failed'?'Lỗi thử nghiệm':null,result:null,created_at:now,updated_at:now,...extra});
 const jobs:any[]=o.jobs==='none'?[]:[...o.jobs==='all'?['s1','s2'].map((s,i)=>job('j'+(8+i),'tts','failed',{payload:{segment_id:s,text:'z'},created_at:'2026-11-22T00:01:00Z'})):[],job('j1','tts','succeeded',{payload:{segment_id:'s1',text:'Xin chào làng chài.'},result:{asset_id:'at1'}}),job('j2','stt','succeeded',{payload:{asset_id:'src1',name:'phong-van.wav'},result:{segments:[{start_ms:0,end_ms:2000,text:'Mới.'}]}}),job('j3','render','succeeded',{payload:{name:'Chương 1',format:'wav',batch:'b1',batch_size:1},result:{asset_id:'ar1'}}),...o.jobs==='all'?[job('j4','tts','running',{project_id:'p2',payload:{segment_id:'s9',text:'y'}}),job('j5','render','queued',{payload:{name:'Bản xuất'}}),job('j6','stt','failed',{payload:{name:'hong.wav'}}),job('j7','render','queued',{payload:{name:'Bản xuất 2'}})]:[]];
 w.__finish=()=>{for(const j of jobs){j.status='succeeded';j.progress=1;j.result=j.result??{asset_id:'x',segments:[{start_ms:0,end_ms:1000,text:'Xong.'}]};}};
 const MODELS=[['vieneu-v3','Giọng đọc tiếng Việt','tts','model'],['whisper-small','Chép lời nhanh','stt','model'],['whisper-turbo','Whisper Large v3 Turbo','stt','model'],['diarization','Phân biệt người nói','stt','model'],['htdemucs','Tách giọng và nhạc nền','separate','model'],['separation-runtime','Gói chạy tách nhạc nền','runtime','runtime']];
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(f:unknown)=>{const id=++w.__cb;w['_'+id]=f;return id;},unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{w.__calls.push({cmd,args:ipc(args??{}),t:performance.now()});switch(cmd){
   case 'plugin:event|listen':if(args.event==='tauri://drag-drop')w.__dropId=args.handler;return 1;
   case 'list_projects':return store.map(p=>({id:p.id,name:p.name,updated_at:p.updated_at,revision:p.revision}));
   case 'load_project':return ipc(store.find(p=>p.id===args.id));
   case 'create_project':{const p=mk('n'+store.length,args.name,[]);store.unshift(p);return ipc(p);}
   case 'save_project':{const next={...ipc(args.project),revision:args.project.revision+1},i=store.findIndex(p=>p.id===next.id);if(i<0)store.unshift(next);else store[i]=next;return ipc(next);}
   case 'delete_project':store.splice(store.findIndex(p=>p.id===args.id),1);return null;
   case 'list_jobs':w.__polls++;return ipc(jobs);
   case 'list_voices':return o.models?[{id:'Hải Đăng',name:'Hải Đăng',kind:'preset',reference_asset_id:null,consent:true,engine_voice_id:'Hải Đăng'},{id:'v1',name:'Giọng thử',kind:'reference',reference_asset_id:'ref1',consent:true,engine_voice_id:null}]:[];
   case 'list_models':return MODELS.map(([id,name,engine,kind])=>({id,name,engine,kind,installed:o.models,revision:'r1abcdef0123456',license:'Apache-2.0',description:''}));
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,total_memory_mb:null,message:''};
   case 'get_settings':return {dictionary:o.projects?{UBND:'ủy ban nhân dân'}:{}};
   case 'plugin:dialog|save':return 'C:/x/ban-xuat.wav';
   case 'get_asset':return {id:args.id,path:'/src.wav',name:'phong-van.wav',duration_ms:60000,sample_rate:16000};
   case 'import_asset':return {id:'ai1',path:args.path,name:'moi.wav',duration_ms:5000,sample_rate:16000};
   case 'read_text_file':return 'Xin chào làng chài. Hẹn gặp lại.';
   case 'list_project_versions':return [{id:'v1',project_id:'p1',revision:1,state_at:now,created_at:now,reason:'auto',segments:2,transcript:3,chars:30,bytes:1000}];
   case 'restore_project_version':{const p=store.find(x=>x.id===args.projectId);p.revision++;return ipc(p);}
   case 'enqueue_job':{const j=job('n'+jobs.length,args.kind,'queued',{project_id:args.projectId,payload:args.payload});jobs.push(j);return ipc(j);}
   default:return null;}}};
};

type Role=Parameters<Page['getByRole']>[0];
// [role, name, scope, first]: `label` finds a field by its label text, `css` by selector, `text` by its text; scope is a CSS selector for the container (the first item of a list scope in MANY).
// A locator must match one element (strict); F(...) marks the few controls that really repeat.
type L=[role:Role|'label'|'css'|'text',name:string|RegExp,scope?:string,first?:'first'];
type Step=L|[L,string]; // a click, or a fill (typing is no click)
const MANY=new Set(['.segment','.transcript-row','.row']);
const F=(l:L):L=>[l[0],l[1],l[2],'first'];
const at=(page:Page,[role,name,scope,first]:L):Locator=>{const root=scope?MANY.has(scope)?page.locator(scope).first():page.locator(scope):page;const loc=role==='label'?root.getByLabel(name,{exact:true}):role==='css'?root.locator(name as string):role==='text'?root.getByText(name,{exact:true}):root.getByRole(role,{name,exact:typeof name==='string'||undefined});return first?loc.first():loc;};
const act=(page:Page,s:Step)=>Array.isArray(s[0])?at(page,s[0] as L).fill(s[1] as string):at(page,s as L).click();
const clicks=(path:Step[])=>path.filter(s=>!Array.isArray(s[0])).length;
const NAVBAR='nav[aria-label="Điều hướng chính"]',TB='.topbar-actions',DRAWER='#queue-drawer';
const QUEUE:L=['button',/^Hàng đợi/,TB]; // its name also says what is running
const NAV=(to:Exclude<At,'start'>):L=>to==='projects'?['button','Thư viện','.topbar']:to==='models'?['button','Cài đặt',TB]:['button',LABEL[to],NAVBAR];
const read=<T>(page:Page,fn:()=>T)=>page.evaluate(fn);
const openPage=(page:Page)=>read(page,()=>(window as any).__page() as string);
const calls=(page:Page,cmd:string)=>page.evaluate(c=>(window as any).__calls.filter((x:any)=>x.cmd===c) as {args:any;t:number}[],cmd);
// Opens the world on the start page, then its first project (which is where the script, the panel and the dock have content) and then `to`.
// Setup clicks are not counted: the counters and the page log start after it.
const open=async(page:Page,world:WK,to:At='tts')=>{
 await page.route(/\/[\w-]+\.wav$/,r=>r.fulfill({body:tone,contentType:'audio/wav'}));
 await page.addInitScript(mock,WORLDS[world]);await page.goto('/');
 if(WORLDS[world].projects&&to!=='start'){await act(page,['button','Mở Dự án 1']);await expect(at(page,['textbox','Nội dung đoạn 2'])).toBeVisible();}
 if(to!=='tts'&&to!=='start')await act(page,NAV(to));
 await expect.poll(()=>openPage(page)).toBe(LABEL[to]);
 await page.evaluate(()=>(window as any).__reset());
};

const SEG='.segment',INSP='.inspector',DOCK='#audio-dock',FOOT='.script-footer',STT='.transcript-panel',ROW='.transcript-row',SPK='.speaker-panel',DICT='.app-dictionary',DIALOG='[role=dialog]',CARD='.row';
const TIME=F(['css','.transcript-row .tr-time']),FOUND:Step=[['textbox','Tìm trong bản chép lời'],'Xin chào'],DASH='Bà Tư - Xin chào.\nÔng Ba - Chào bà.';
// The folds and menus, each one opening click.
const MORE:L=['text','Thêm gói'],PACK:L=F(['button','Tải gói','details:has(>summary:text-is("Thêm gói"))']),ADV:L=['text','Nâng cao'],MAKE:L=['button','Tạo giọng mới Từ tệp có sẵn hoặc thu 10 giây'],SHARED:L=['text','Từ điển phát âm chung'],TUNE:L=['text','Chỉnh âm',INSP],WORDS:L=['text','Từ điển phát âm',INSP],SAVE:L=['button','Tùy chọn lưu',DOCK],STT_OPTIONS:L=['button','Tùy chọn'],SAVE_TEXT:L=['button','Lưu…',STT],MENU:L=['button','Thao tác khác cho đoạn 1',SEG],PASTE:L=['button','Dán nhiều đoạn',FOOT],VOICE:L=['button',/^Đổi giọng/,DOCK],VERSIONS:L=['button','Lịch sử phiên bản',TB],NEWS:L=['button','Có gì mới'];
type Row=[id:string,world:WK,page:At,path:Step[],target:L,state?:Step[]];
const each=<T extends string>(names:readonly T[],row:(n:T)=>Row)=>names.map(row);
const dictionary=(what:string,page:At,path:Step[],scope:string,entry:string):Row[]=>[...each(['textbox:Từ gốc','textbox:Cách đọc','button:Thêm cách đọc','button:Nhập CSV','button:Lưu CSV'],s=>{const [role,name]=s.split(':');return [`${what}: ${name}`,'studio',page,path,[role as Role,name,scope]];}),[`${what}: ${entry}`,'studio',page,path,['button',entry,scope]]];
// [id, world, page, clicks before the control is there, the control, steps that put the page in the state where the control applies (set up like open(): not counted)]
const ROWS:Row[]=[
 // Top bar: on every page.
 ...each(['projects','tts','stt','voices','models'],to=>[`top bar: ${LABEL[to]}`,'fresh','start',[],NAV(to)]),
 ['top bar: Hàng đợi','fresh','start',[],QUEUE],
 ['top bar: Tên dự án','studio','tts',[],['textbox','Tên dự án','.topbar']],
 ['top bar: save state','studio','tts',[],['button',/^(Đã|Chưa|Đang) lưu/,'.topbar']],
 ['top bar: Hoàn tác','studio','tts',[],['button','Hoàn tác (Ctrl+Z)',TB]],
 ['top bar: Làm lại','studio','tts',[],['button','Làm lại (Ctrl+Shift+Z)',TB]],
 ['top bar: Lịch sử phiên bản','studio','tts',[],VERSIONS],
 ['versions: Khôi phục','studio','tts',[VERSIONS],['button',/^Khôi phục trạng thái lúc/,DIALOG]],
 ['versions: Đóng lịch sử phiên bản','studio','tts',[VERSIONS],['button','Đóng lịch sử phiên bản',DIALOG]],
 ['top bar: Chỉnh','studio','tts',[],['button','Chỉnh',TB]],
 // The start page: nothing typed yet, no voice pack; then with the pack and projects.
 ['start: Nội dung cần đọc','fresh','start',[],['textbox','Nội dung cần đọc']],
 ['start: Tải giọng rồi đọc','fresh','start',[],['button',/^Tải giọng rồi đọc \(\d+ MB\)$/]],
 ['start: Tên - lời','fresh','start',[[['textbox','Nội dung cần đọc'],DASH]],['checkbox','Đọc theo vai, không đọc tên ở đầu dòng']],
 ...each(['Mở tệp chữ','Chép lời từ âm thanh','Mở bài mẫu'],n=>[`start: ${n}`,'fresh','start',[],['button',n]]),
 ['start: Nghe bài mẫu','studio','start',[],['button','Nghe bài mẫu']],
 ...each(['Hải Đăng','Giọng thử'],n=>[`start: ${n}`,'studio','start',[],['button',n,'main']]),
 ['start: Đọc','studio','start',[],['button','Đọc','.composer']],
 ['start: Gần đây','studio','start',[],['button','Mở Dự án 1']],
 // The reading page: script, panel, dock.
 ['script: Đến phần nghe và lưu','studio','tts',[],['link','Đến phần nghe và lưu']],
 ['script: a chapter','studio','tts',[],F(['button',/^Chương \d+ · \d+ đoạn$/])],
 ['script: Tải (the missing voice pack)','bare','tts',[],['button',/^Tải \(\d+ MB\)$/]],
 ['segment: Nội dung','studio','tts',[],['textbox','Nội dung đoạn 1',SEG]],
 ['segment: Nhân vật','studio','tts',[],['textbox','Nhân vật đoạn 1',SEG]],
 ...each(['Nghe từ đoạn 1','Tạo bản đọc mới','Chi tiết đoạn 1','Xóa đoạn','Thao tác khác cho đoạn 1'],n=>[`segment: ${n}`,'studio','tts',[],['button',n,SEG]]),
 ['segment: Tạo giọng','studio','tts',[],['button','Tạo giọng','.segment.selected'],[['button','Thêm đoạn',FOOT],[['textbox','Nội dung đoạn 3'],'Câu mới.']]], // state: a new segment, with no audio yet
 ...each(['Chia đoạn tại con trỏ','Gộp với đoạn sau','Chèn khoảng nghỉ 0,5 giây tại con trỏ','Chèn tiếng thở dài tại con trỏ','Đưa đoạn lên','Đưa đoạn xuống'],n=>[`segment: ${n}`,'studio','tts',[MENU],['menuitem',n,SEG]]),
 ...each(['Thêm đoạn','Dán nhiều đoạn','Mở tệp chữ'],n=>[`footer: ${n}`,'studio','tts',[],['button',n,FOOT]]),
 ['paste: Nội dung cần thêm','studio','tts',[PASTE],['textbox','Nội dung cần thêm',DIALOG]],
 ['paste: Tên - lời','studio','tts',[PASTE,[['textbox','Nội dung cần thêm'],DASH]],['checkbox','Dòng “Tên - lời” cũng là lời nhân vật',DIALOG]],
 ['paste: Thêm','studio','tts',[PASTE],['button',/^Thêm( \d+ đoạn)?$/,DIALOG]],
 ['paste: Đóng dán nhiều đoạn','studio','tts',[PASTE],['button','Đóng dán nhiều đoạn',DIALOG]],
 ['panel: Giọng đoạn','studio','tts',[],['combobox','Giọng đoạn 1',INSP]],
 ['panel: Thêm giọng…','studio','tts',[],['button','Thêm giọng…',INSP]],
 ['panel: Tốc độ','studio','tts',[],['combobox','Tốc độ đọc đoạn 1',INSP]],
 ['panel: Bản đọc đang dùng','studio','tts',[],['combobox','Bản đọc đang dùng',INSP]],
 ['panel: Chỉnh âm','studio','tts',[],TUNE],
 ['panel: Chương','studio','tts',[TUNE],['textbox','Chương',INSP]],
 ...each(['Nghỉ sau (ms)','Âm lượng (dB)','Cắt đầu (ms)','Cắt cuối (ms)','To dần (ms)','Nhỏ dần (ms)'],n=>[`panel: ${n}`,'studio','tts',[TUNE],['spinbutton',n,INSP]]),
 ...each(['Tự nhiên','Đều như đoạn này'],n=>[`panel: ${n}`,'studio','tts',[TUNE],['button',n,INSP]]),
 ['panel: Chữ sẽ được đọc','studio','tts',[],['text','Chữ sẽ được đọc',INSP]],
 ['panel: Phân vai, giọng','studio','tts',[],['combobox','Giọng của Nhân vật 1',INSP]],
 ['panel: Phân vai, nghe giọng','studio','tts',[],['button','Nghe giọng của Nhân vật 1',INSP]],
 ['panel: Độ kỹ','studio','tts',[],['combobox','Độ kỹ',INSP]],
 ...each(['Đọc từ tiếng Anh','Tự nghe kiểm'],n=>[`panel: ${n}`,'studio','tts',[],['checkbox',n,INSP]]),
 ['panel: Tạo giọng tất cả','studio','tts',[],['button','Tạo giọng tất cả',INSP]],
 ['panel: Từ điển phát âm','studio','tts',[],WORDS],
 ...dictionary('panel dictionary','tts',[WORDS],INSP,'Xóa TPHCM'),
 ['dock: Nghe','studio','tts',[],['button','Nghe',DOCK]],
 ['dock: Đổi giọng','studio','tts',[],VOICE],
 ['voice picker: Tốc độ đọc','studio','tts',[VOICE],['combobox','Tốc độ đọc',DIALOG]],
 ...each(['Giọng thử Giọng của bạn','Thêm giọng của bạn…','Xong','Đóng chọn giọng'],n=>[`voice picker: ${n}`,'studio','tts',[VOICE],['button',n,DIALOG]]),
 ['dock: So sánh bản đọc','studio','tts',[],['toolbar','So sánh bản đọc',DOCK]],
 ['dock: Bản 1','studio','tts',[],['button',/^Bản 1 · /,DOCK]],
 ['dock: Bản 2','studio','tts',[],['button',/^Bản 2 · /,DOCK]],
 ['dock: Dùng bản này','studio','tts',[['button',/^Bản 2 · /,DOCK]],['button','Dùng bản này',DOCK]],
 ['dock: Dừng','studio','tts',[['button',/^Bản 2 · /,DOCK]],['button','Dừng',DOCK]],
 ...each(['Cắt đầu','Cắt cuối'],n=>[`dock: waveform ${n}`,'studio','tts',[],['slider',n,DOCK]]),
 ['dock: Lưu âm thanh','studio','tts',[],['button','Lưu âm thanh',DOCK]],
 ['dock: Thôi lưu','studio','tts',[],['button','Thôi lưu',DOCK],[['button','Thêm đoạn',FOOT],[['textbox','Nội dung đoạn 3'],'Câu mới.'],['button','Lưu âm thanh',DOCK]]], // state: saving, and one segment still needs its audio
 ['dock: Tùy chọn lưu','studio','tts',[],SAVE],
 ['dock: Định dạng âm thanh','studio','tts',[SAVE],['combobox','Định dạng âm thanh',DOCK]],
 ...each(['Cân âm lượng','Theo mốc phụ đề','Mỗi chương một tệp'],n=>[`dock: ${n}`,'studio','tts',[SAVE],['checkbox',n,DOCK]]),
 ['dock: Giữ nhạc nền','studio','tts',[SAVE],['checkbox','Giữ nhạc nền',DOCK],[SAVE,['checkbox','Theo mốc phụ đề',DOCK],SAVE]], // state: subtitle timing is on and the options are closed again
 ['dock: Lưu phụ đề (SRT)','studio','tts',[SAVE],['button','Lưu phụ đề (SRT)',DOCK]],
 // The transcribing page: nothing yet and no pack; then a transcript with a source audio, two speakers and a suspect row.
 ['stt: Tải (the missing pack)','fresh','stt',[],['button',/^Tải \(\d+ MB\)$/]],
 ['stt: Chọn tệp để chép lời','fresh','stt',[],['button','Chọn tệp để chép lời']],
 ['stt: Tự gõ từng dòng','fresh','stt',[],['button','Tự gõ từng dòng']],
 ['stt: Phân biệt người nói','studio','stt',[],['checkbox','Phân biệt người nói']],
 ['stt: Tùy chọn','studio','stt',[],STT_OPTIONS],
 ...each(['Ngôn ngữ chép lời','Độ chính xác chép lời','Số người nói'],n=>[`stt: ${n}`,'studio','stt',[STT_OPTIONS],['combobox',n]]),
 ['stt: source audio player','studio','stt',[],['css','.source-player audio']],
 ['stt: Tốc độ nghe','studio','stt',[],['combobox','Tốc độ nghe']],
 ['stt: Theo lời khi phát','studio','stt',[],['button','Theo lời khi phát']],
 ['stt: search','studio','stt',[],['textbox','Tìm trong bản chép lời']],
 ['stt: Thay bằng','studio','stt',[FOUND],['textbox','Thay bằng']],
 ['stt: Thay N chỗ','studio','stt',[FOUND],['button',/^Thay \d+ chỗ$/]],
 ['stt: dòng đáng ngờ','studio','stt',[],['button',/^\d+ dòng đáng ngờ$/,STT]],
 ['stt: Thêm dòng','studio','stt',[],['button','Thêm dòng',STT]],
 ['stt: Đọc bản này','studio','stt',[],['button','Đọc bản này',STT]],
 ['stt: Lưu…','studio','stt',[],SAVE_TEXT],
 ...each(['Chữ (TXT)','Phụ đề (SRT)','Phụ đề web (VTT)'],n=>[`stt: ${n}`,'studio','stt',[SAVE_TEXT],['menuitem',n,STT]]),
 ['stt speakers: Nghe mẫu','studio','stt',[],['button','Nghe mẫu Người 1',SPK]],
 ['stt speakers: Gộp vào','studio','stt',[],['combobox','Gộp Người 1 vào',SPK]],
 ['stt speakers: Gộp','studio','stt',[],['button','Gộp Người 1',SPK]],
 ['stt row: Người nói','studio','stt',[],['combobox',/^Người nói tại/,ROW]],
 ['stt row: Phát từ','studio','stt',[],['button',/^Phát từ/,ROW]],
 ['stt row: time','studio','stt',[],['button',/^0:0\d,000 – 0:0\d,000$/,ROW]],
 ...each(['Bắt đầu','Kết thúc'],n=>[`stt row: time editor, ${n}`,'studio','stt',[TIME],['textbox',n,ROW]]),
 ['stt row: Lời nói','studio','stt',[],['textbox',/^Lời nói tại/,ROW]],
 ...each(['Chia đoạn tại giữa số từ','Gộp sau','Xóa dòng'],n=>[`stt row: ${n}`,'studio','stt',[],['button',n,ROW]]),
 // The queue, from any page.
 ...each(['Làm mới','Đóng hàng đợi','Lưu tất cả chương','Dùng bản chép lời','Mở đoạn này','Lưu tệp'],n=>[`queue: ${n}`,'busy','tts',[QUEUE],['button',n,DRAWER]]),
 ['queue: Hủy N việc đang chờ','busy','tts',[QUEUE],['button','Hủy 2 việc đang chờ',DRAWER]],
 ['queue: Tạo lại N đoạn lỗi','busy','tts',[QUEUE],['button',/^Tạo lại \d+ đoạn lỗi$/,DRAWER]],
 ...each(['Hủy','Thử lại'],n=>[`queue: ${n}`,'busy','tts',[QUEUE],F(['button',n,DRAWER])]),
 // The library.
 ['library: Dự án mới','studio','projects',[],['button','Dự án mới']],
 ['library: Mở','studio','projects',[],['button','Mở Dự án 1',CARD]],
 ['library: Xóa dự án','studio','projects',[],['button','Xóa dự án Dự án 1',CARD]],
 ['library: Mở bài mẫu','fresh','projects',[],['button','Mở bài mẫu','.empty']],
 // The settings page.
 ['settings: Tải gói','fresh','models',[],F(['button','Tải gói'])],
 ['settings: Chi tiết','fresh','models',[],F(['text','Chi tiết'])],
 ['settings: Tải gói in Thêm gói','fresh','models',[MORE],PACK],
 ['settings: Kiểm tra lại gói','studio','models',[],['button','Kiểm tra lại gói']],
 ...each(['Giọng thử Giọng của bạn','Hải Đăng Nam · tự nhiên','Tạo giọng mới Từ tệp có sẵn hoặc thu 10 giây','Nghe','Dùng cho Nhân vật 1','Đọc bài mới','Đọc thử','Tất cả','Nữ','Nam','Mở tệp giọng'],n=>[`voices: ${n}`,'studio','voices',[],['button',n,'main']]),
 ...each(['Đổi tên giọng Giọng thử','Nâng cấp giọng','Lưu ra tệp','Xóa giọng Giọng thử'],n=>[`voices: ${n}`,'studio','voices',[['button','Giọng thử Giọng của bạn','main']],['button',n,'main']]),
 ['voices: the sentence to try','studio','voices',[],['textbox','Cho giọng này đọc thử câu của bạn']],
 ['voices: the search','studio','voices',[],['searchbox','Tìm giọng']],
 ['making a voice: Tên giọng','studio','voices',[MAKE],['textbox','Tên giọng']],
 ...each(['Tất cả giọng','Chọn tệp có sẵn','Thu giọng','Thêm giọng'],n=>[`making a voice: ${n}`,'studio','voices',[MAKE],['button',n,'main']]),
 ['making a voice: consent','studio','voices',[MAKE],['checkbox','Tôi có quyền dùng giọng trong mẫu này.']],
 ...dictionary('shared dictionary','models',[SHARED],DICT,'Xóa UBND'),
 ...each(['Theo hệ thống','Sáng','Tối','Tương phản cao'],n=>[`settings: ${n}`,'fresh','models',[],['button',n]]),
 ['settings: the reading key','fresh','models',[],['checkbox','Bôi đen chữ ở bất kỳ ứng dụng nào rồi bấm phím để nghe']],
 ['settings: Đổi phím đọc','fresh','models',[],['button','Đổi phím đọc, đang là Ctrl + Alt + G']],
 ['settings: Giữ sẵn giọng đọc','fresh','models',[],['checkbox','Giữ sẵn giọng đọc trong bộ nhớ, bấm là nghe ngay']],
 ['settings: Vang vẫn chạy','fresh','models',[],['checkbox','Đóng cửa sổ thì Vang vẫn chạy cạnh đồng hồ, để phím này luôn dùng được']],
 ['settings: Tự kiểm tra và tải bản mới','studio','models',[],['checkbox','Tự kiểm tra và tải bản mới']],
 ['settings: Kiểm tra ngay','studio','models',[],['button','Kiểm tra ngay']],
 ['settings: Có gì mới','studio','models',[],NEWS],
 ...each(['Đã hiểu','Đóng Có gì mới'],n=>[`news: ${n}`,'studio','models',[NEWS],['button',n,DIALOG]]),
 ...each(['Đọc','Chép lời','Lưu tệp','Tải gói','Làm sạch mẫu giọng'],n=>[`settings: engine for ${n}`,'studio','models',[ADV],['combobox',n]]),
 ['settings: Lưu nhật ký chẩn đoán','studio','models',[ADV],['button','Lưu nhật ký chẩn đoán']],
];
// The controls on screen that no row names. Numbers are read as one: the row for "Nội dung đoạn 1" stands for every segment.
const same=(s:string)=>s.replace(/\d+/g,'#');
const unlisted=async(page:Page)=>{const roles='button|textbox|searchbox|combobox|checkbox|radio|switch|slider|spinbutton|menuitem|link|tab|option',seen=[...(await page.locator('body').ariaSnapshot()).matchAll(new RegExp(`^\\s*- '?(${roles})(?: "((?:[^"\\\\]|\\\\.)*)")?`,'gm'))].map(m=>[m[1],m[2]??'']);
 return [...new Set(seen.filter(([role,name])=>role!=='option'&&!ROWS.some(([,,,,[r,n]])=>(r===role)&&(typeof n==='string'?same(n)===same(name):n.test(name)))).map(x=>x.join(' ')))];};
const visited=new Set<string>(),route=([,world,page,path,,state]:Row)=>JSON.stringify([world,page,path,state],(_,v)=>v instanceof RegExp?String(v):v);
const LOOKS=new Set(ROWS.filter(r=>!visited.has(route(r))&&visited.add(route(r)))); // the first row of each route also checks what is on screen
for(const row of ROWS){const [id,world,page,path,target,state]=row;test(`reach ${page} | ${id}`,async({page:p})=>{
 await open(p,world,page);
 if(state){for(const s of state)await act(p,s);await p.evaluate(()=>(window as any).__reset());}
 for(const s of path)await act(p,s);
 await expect(at(p,target),id).toBeVisible();
 const n=await read(p,()=>(window as any).__clicks as number);
 expect(n,'trusted clicks on the path').toBe(clicks(path));
 expect(clicks(path)+1,'the opening clicks plus the click that uses the control: at most 2').toBeLessThanOrEqual(2);
 if(LOOKS.has(row))expect(await unlisted(p),'on screen, but in no row').toEqual([]);
});}
test('only the rows of states that a click makes set one up before their counted clicks',()=>{expect(ROWS.filter(r=>r[5]).map(r=>r[0])).toEqual(['segment: Tạo giọng','dock: Thôi lưu','dock: Giữ nhạc nền']);});
test('with the panel closed, "Chỉnh" and "Chi tiết đoạn 1" each open it with one click, and the voice needs neither',async({page})=>{
 await open(page,'studio');const shut=async()=>{await act(page,['button','Chỉnh',TB]);await expect(page.locator(INSP)).toHaveCount(0);await page.evaluate(()=>(window as any).__reset());};
 for(const way of [['button','Chỉnh',TB],['button','Chi tiết đoạn 1',SEG]] as L[]){
  await shut();await act(page,way);await expect(at(page,['combobox','Giọng đoạn 1',INSP])).toBeVisible();expect(await read(page,()=>(window as any).__clicks as number)).toBe(1);
 }
 await shut();await act(page,VOICE);await expect(at(page,['button','Giọng thử Giọng của bạn',DIALOG])).toBeVisible();
});
// A save that failed leaves the text on screen; "Tải lại" then comes with the message, with no click to reach it.
test('reach tts | error: Tải lại',async({page:p})=>{
 await open(p,'busy');
 await p.evaluate(()=>{const w=window as any,orig=w.__TAURI_INTERNALS__.invoke;w.__TAURI_INTERNALS__.invoke=async(c:string,a:any)=>{if(c!=='save_project')return orig(c,a);w.__calls.push({cmd:c,args:a});throw 'WORKER_ERROR: disk full';};});
 await act(p,[['textbox','Nội dung đoạn 1'],'Xin chào lại.']);
 await expect(at(p,['button','Tải lại','[role=alert]'])).toBeVisible();
 expect(await read(p,()=>(window as any).__clicks as number),'trusted clicks on the path').toBe(0);
});
// Each page at most 2 clicks from anywhere: the pages and the queue are in the top bar (1), the voice library is the settings page, then its section (2).
const PAGE_PATH:Record<Dest,Step[]>={tts:[NAV('tts')],stt:[NAV('stt')],voices:[NAV('voices')],jobs:[QUEUE],projects:[NAV('projects')],models:[NAV('models')]};
for(const from of ['tts','models'] as const)for(const to of Object.keys(PAGE_PATH) as Dest[])if(to!==from)test(`page ${to} from ${from}`,async({page})=>{
 await open(page,'studio',from);
 for(const s of PAGE_PATH[to])await act(page,s);
 if(to==='jobs')await expect(page.locator(DRAWER)).toBeVisible(); // the queue opens on the page the user is on, which stays
 await expect.poll(()=>openPage(page)).toBe(LABEL[to==='jobs'?from:to]);
 const n=await read(page,()=>(window as any).__clicks as number);
 expect(n).toBe(clicks(PAGE_PATH[to]));expect(n).toBeLessThanOrEqual(2);
});

// Page log: the scenario starts on `from`, runs the action, and the page must be `lands` for good (it is read again after 500 ms, so a late jump is caught).
// A page change must follow a trusted input, except a native drop, which the host delivers.
const paletteOption=(name:string)=>async(p:Page)=>{await p.keyboard.press('Control+k');await p.getByRole('dialog',{name:'Bảng lệnh'}).getByRole('option',{name,exact:true}).click();};
const drop=(path:string)=>async(p:Page)=>{await expect.poll(()=>read(p,()=>!!(window as any).__dropId)).toBe(true);await p.evaluate(x=>(window as any).__drop([x]),path);};
// What the action did on the backend, so a row that stays on its page fails when its button does nothing.
const queued=(kind:string)=>async(p:Page)=>{await expect.poll(async()=>(await calls(p,'enqueue_job')).map(c=>c.args.kind)).toContain(kind);};
const downloads=(want:object[])=>async(p:Page)=>{await expect.poll(async()=>(await calls(p,'download_model')).map(c=>c.args)).toEqual(want);};
const drawer=(p:Page)=>expect(p.locator(DRAWER)).toBeVisible();
type Scenario=[id:string,world:WK,from:At,run:(p:Page)=>Promise<unknown>,lands:At,native?:true,effect?:(p:Page)=>Promise<unknown>];
const SCENARIOS:Scenario[]=[
 ...(['tts','stt','projects'] as const).map((to):Scenario=>[`top bar to ${LABEL[to]}`,'studio','models',p=>act(p,NAV(to)),to]),
 ['top bar to Cài đặt','studio','tts',p=>act(p,NAV('models')),'models'],
 ['"Hàng đợi" opens the queue drawer, the page stays','studio','models',p=>act(p,QUEUE),'models',undefined,drawer],
 ['"Mở bài mẫu" in an empty library','fresh','projects',p=>act(p,['button','Mở bài mẫu','.empty']),'tts'],
 ['a project of the library','studio','projects',p=>act(p,['button','Mở Dự án 2']),'tts'],
 ['"Dự án mới" in the library','studio','projects',p=>act(p,['button','Dự án mới']),'tts',undefined,p=>expect(at(p,['textbox','Nội dung cần đọc'])).toBeFocused()],
 ['"Chép lời từ âm thanh" on the start page','fresh','start',p=>act(p,['button','Chép lời từ âm thanh']),'stt'],
 ['drop a script file','studio','models',drop('C:/x/kich-ban.txt'),'tts',true],
 ['drop a PDF file','studio','models',drop('C:/x/kich-ban.pdf'),'tts',true],
 ['drop an audio file','studio','tts',drop('C:/x/phong-van.wav'),'stt',true],
 ['"Khôi phục" a version','studio','stt',async p=>{await act(p,VERSIONS);await act(p,['button',/^Khôi phục trạng thái lúc/,DIALOG]);},'tts'],
 ['"Dùng bản chép lời" in the queue drawer','studio','tts',async p=>{await act(p,QUEUE);await act(p,['button','Dùng bản chép lời',DRAWER]);},'stt'],
 ['"Mở đoạn này" in the queue drawer','studio','stt',async p=>{await act(p,QUEUE);await act(p,['button','Mở đoạn này',DRAWER]);},'tts'],
 ['"Đọc bản này"','studio','stt',p=>act(p,['button','Đọc bản này',STT]),'tts'],
 ['"Lưu âm thanh"','studio','tts',p=>act(p,['button','Lưu âm thanh',DOCK]),'tts',undefined,queued('render')],
 ['"Mỗi chương một tệp", "Lưu âm thanh"','studio','tts',async p=>{await act(p,SAVE);await act(p,['checkbox','Mỗi chương một tệp',DOCK]);await act(p,['button','Lưu âm thanh',DOCK]);},'tts',undefined,queued('render')],
 ['"Thêm giọng…" next to the voice select, which opens the making of a voice with the focus on it','studio','tts',p=>act(p,['button','Thêm giọng…',INSP]),'voices',undefined,async p=>{await expect(at(p,['textbox','Tên giọng'])).toBeVisible();await expect(p.getByRole('heading',{name:'Tạo giọng',exact:true})).toBeFocused();}],
 ['the arrow keys through every voice of the voice select','studio','tts',async p=>{await at(p,['combobox','Giọng đoạn 1',INSP]).focus();for(const k of ['ArrowDown','ArrowDown','ArrowUp','ArrowUp'])await p.keyboard.press(k);},'tts',undefined,p=>expect(at(p,['combobox','Giọng đoạn 1',INSP])).toBeFocused()],
 ['"Thêm giọng của bạn…" in the voice picker','studio','tts',async p=>{await act(p,VOICE);await act(p,['button','Thêm giọng của bạn…',DIALOG]);},'voices',undefined,p=>expect(at(p,['textbox','Tên giọng'])).toBeVisible()],
 ['"Tải" of the missing voice pack','bare','tts',p=>act(p,['button',/^Tải \(\d+ MB\)$/]),'tts',undefined,downloads([{id:'vieneu-v3'}])],
 ['"Tải" of the missing transcribing pack','fresh','stt',p=>act(p,['button',/^Tải \(\d+ MB\)$/]),'stt',undefined,downloads([{id:'whisper-small'}])],
 ['"Tải gói" in the settings','fresh','models',p=>act(p,F(['button','Tải gói'])),'models',undefined,downloads([{id:'vieneu-v3'}])],
 ['"Kiểm tra lại gói"','studio','models',p=>act(p,['button','Kiểm tra lại gói']),'models',undefined,downloads([{id:'separation-runtime'}])],
 ['"Đồng ý và tải" of a pack with its own licence','fresh','models',async p=>{await act(p,MORE);await act(p,['css','#pack-action']);await act(p,['button','Đồng ý và tải',DIALOG]);},'models',undefined,downloads([{id:'separation-runtime',licenseAccepted:true}])],
 ...([['Đi tới Đọc','tts'],['Mở Thư viện','projects'],['Mở Cài đặt','models'],['Đi tới Giọng','voices'],['Tạo giọng của bạn','voices'],['Dự án mới','tts'],['Nghe từ đoạn đang chọn (Space)','tts'],['Lưu âm thanh','tts'],['Đóng Chỉnh','tts'],['Thêm đoạn','tts'],['Tạo thêm một bản đọc cho đoạn đang chọn','tts'],['Mở bài mẫu Làng chài','tts']] as const).map(([n,lands]):Scenario=>[`palette "${n}"`,'studio','stt',paletteOption(n),lands]),
 ['palette "Tạo giọng tất cả"','studio','stt',async p=>{await act(p,NAV('tts'));await act(p,['button','Thêm đoạn',FOOT]);await act(p,[['textbox','Nội dung đoạn 3'],'Câu mới.']);await act(p,NAV('stt'));await paletteOption('Tạo giọng tất cả')(p);},'tts',undefined,queued('tts')], // it needs a segment with no audio
 ['palette "Đi tới Chép lời"','studio','models',paletteOption('Đi tới Chép lời'),'stt'],
 ['palette "Mở Hàng đợi" opens the queue drawer, the page stays','studio','stt',paletteOption('Mở Hàng đợi'),'stt',undefined,drawer],
 ['quick open (Ctrl+P, a project)','studio','stt',async p=>{await p.keyboard.press('Control+p');await p.getByRole('dialog',{name:'Mở nhanh dự án'}).getByRole('option',{name:'Dự án 2',exact:true}).click();},'tts'],
];
for(const [id,world,from,run,to,native,effect] of SCENARIOS)test(`page log ${id}`,async({page})=>{
 await open(page,world,from);
 await run(page);await effect?.(page);
 const lands=LABEL[to],stay=lands===LABEL[from]; // the action does not move the user
 if(!stay)await expect.poll(()=>openPage(page)).toBe(lands);
 await page.waitForTimeout(500);expect(await openPage(page)).toBe(lands);
 const log=(await read(page,()=>(window as any).__log as {from:string;to:string;input:{kind:string;name:string}|null}[])).filter(e=>e.from);
 if(stay){expect(log,'no page change').toEqual([]);return;}
 expect(log.at(-1)?.to).toBe(lands);
 expect(log.at(-1)?.input===null,`a ${native?'native drop has no DOM input':'trusted input precedes the page change'}: ${JSON.stringify(log.at(-1))}`).toBe(!!native);
});
test('page log: finishing background work never moves the page',async({page})=>{
 await open(page,'busy','tts');
 const start=await read(page,()=>(window as any).__polls as number);
 await page.evaluate(()=>(window as any).__finish());
 await page.waitForFunction(n=>(window as any).__polls>=n,start+2);
 await expect(at(page,['button','Hàng đợi',TB])).toBeVisible(); // the button names no running job any more: the app has taken the new job states in
 await page.waitForTimeout(500);expect(await openPage(page)).toBe(LABEL.tts);
 expect((await read(page,()=>(window as any).__log as unknown[])).length).toBe(0);
});

// Shortcuts, and what each does.
test('Ctrl+K opens the command palette and Escape closes it',async({page})=>{
 await open(page,'studio');await page.keyboard.press('Control+k');const d=page.getByRole('dialog',{name:'Bảng lệnh'});
 await expect(d).toBeVisible();await page.keyboard.press('Escape');await expect(d).toHaveCount(0);
});
test('Ctrl+P opens quick open and Escape closes it',async({page})=>{
 await open(page,'studio');await page.keyboard.press('Control+p');const d=page.getByRole('dialog',{name:'Mở nhanh dự án'});
 await expect(d).toBeVisible();await page.keyboard.press('Escape');await expect(d).toHaveCount(0);
});
test('? opens the shortcut sheet and Escape closes it',async({page})=>{
 await open(page,'studio');await page.keyboard.press('?');const d=page.getByRole('dialog',{name:'Phím tắt'});
 await expect(d).toBeVisible();await page.keyboard.press('Escape');await expect(d).toHaveCount(0);
});
test('Ctrl+S saves the project at once, before the 0.9 s autosave',async({page})=>{
 await open(page,'studio');await at(page,['textbox','Nội dung đoạn 1']).fill('Xin chào lại.');
 const edited=await read(page,()=>performance.now());await page.keyboard.press('Control+s');
 await expect.poll(async()=>(await calls(page,'save_project')).length).toBeGreaterThan(0);
 expect((await calls(page,'save_project'))[0].t-edited,'ms from the edit to the first save').toBeLessThan(600);
});
test('Ctrl+Enter in a segment queues its voice',async({page})=>{
 await open(page,'studio');await at(page,['textbox','Nội dung đoạn 2']).click();await page.keyboard.press('Control+Enter');
 await expect.poll(async()=>(await calls(page,'enqueue_job')).map(c=>c.args.kind)).toEqual(['tts']);
});
test('Ctrl+F on the transcript page focuses the search box',async({page})=>{
 await open(page,'studio','stt');await page.keyboard.press('Control+f');await expect(at(page,['textbox','Tìm trong bản chép lời'])).toBeFocused();
});
test('Ctrl+Z and Ctrl+Y undo and redo an added segment',async({page})=>{
 await open(page,'studio');await at(page,['button','Thêm đoạn','.script-footer']).click(); // a segment with no take (undo and redo keep a segment that has takes, so its audio is never lost)
 const third=at(page,['textbox','Nội dung đoạn 3']);await expect(third).toBeVisible();
 await page.keyboard.press('Control+z');await expect(third).toHaveCount(0);
 await page.keyboard.press('Control+y');await expect(third).toBeVisible();
});
test('Escape in the segment details goes back to the segment text',async({page})=>{
 await open(page,'studio');await act(page,TUNE);await at(page,['textbox','Chương',INSP]).focus();await page.keyboard.press('Escape');
 await expect(at(page,['textbox','Nội dung đoạn 1'])).toBeFocused();
});
test('Alt+ArrowUp and Alt+ArrowDown move a segment',async({page})=>{
 await open(page,'studio');
 await at(page,['textbox','Nội dung đoạn 2']).click();await page.keyboard.press('Alt+ArrowUp');
 await expect(at(page,['textbox','Nội dung đoạn 1'])).toHaveValue('Hẹn gặp lại.');
 await at(page,['textbox','Nội dung đoạn 1']).click();await page.keyboard.press('Alt+ArrowDown');
 await expect(at(page,['textbox','Nội dung đoạn 1'])).toHaveValue('Xin chào làng chài.');
});
