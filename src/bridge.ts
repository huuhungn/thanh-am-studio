import {Channel,convertFileSrc,invoke,isTauri} from '@tauri-apps/api/core';
import {open,save} from '@tauri-apps/plugin-dialog';
import {fileName,uid} from './domain';
import {UTF8_HINT} from './csv';
import type {AppSettings,Project,ProjectSummary,Voice} from './types';
export const desktop=isTauri();
/** Tells the app a file was saved, so it can offer to show it in Explorer. */
export const SAVED_EVENT='vang-saved';
const announceSaved=(path:string)=>window.dispatchEvent(new CustomEvent(SAVED_EVENT,{detail:path}));
// Every localStorage key keeps the first name's prefix: a renamed key would lose what is stored under it.
const KEY='thanh-am-preview-projects-v1',SETTINGS_KEY='thanh-am-preview-settings-v1';
function projects():Project[]{try{return JSON.parse(localStorage.getItem(KEY)||'[]');}catch{return [];}}
const persist=(list:Project[])=>localStorage.setItem(KEY,JSON.stringify(list));
const ERRORS:Record<string,string>={INVALID_VOICE_FILE:'Không mở được tệp giọng này: tệp đã hỏng hoặc không phải tệp giọng của Vang.',VOICE_FILE_NEWER:'Tệp giọng này do một bản Vang mới hơn tạo ra. Hãy cập nhật Vang rồi mở lại.',RECORDING_IN_USE:'Một bản thu của giọng này đang mở trong chương trình khác nên Vang chưa sửa lại được. Hãy đóng chương trình đó rồi mở lại tệp giọng.',VOICE_FILE_TOO_LARGE:'Tệp giọng quá lớn: các bản ghi âm của giọng vượt 500 MB.',VOICE_FILE_NAME:'Tên tệp giọng phải có đuôi .vangvoice.','INVALID_VOICE: a recording is not audio':'Có bản thu không phải tệp âm thanh. Hãy bỏ nó ra hoặc chọn tệp khác.',VOICE_BUSY:'Giọng này đang được dùng trong Hàng đợi nên chưa sửa hay xóa được. Chờ đọc xong, hoặc mở Hàng đợi và hủy các việc đang chờ; việc đã hủy vẫn thử lại được sau đó.',INVALID_COVER:'Không đọc được ảnh bìa này. Hãy chọn một ảnh JPEG hoặc PNG khác.',INVALID_AUTHOR:'Tên tác giả quá dài hoặc không dùng được. Hãy sửa ô Tác giả rồi lưu lại.',AUTOSTART:'Windows không cho đổi việc mở Vang khi bật máy. Có thể một phần mềm bảo vệ hoặc chính sách của máy đang chặn.',MODEL_BUSY:'vang-cli đang tải gói này. Chờ tải xong rồi thử lại.',INVALID_SEGMENT:'Có giá trị chỉnh âm ngoài giới hạn nên chưa lưu được. Hãy kiểm tra lại mục Chỉnh âm.',INVALID_DOCX:'Không đọc được tệp Word này. Hãy mở bằng Word rồi lưu lại dạng .docx.',INVALID_EPUB:'Không đọc được tệp sách này. Tệp có thể đã hỏng hoặc không phải EPUB.',INVALID_PDF:'Không đọc được tệp PDF này. Tệp có thể đã hỏng.',PDF_LOCKED:'Tệp PDF này có mật khẩu. Hãy lưu một bản không có mật khẩu rồi mở lại.',PDF_NO_TEXT:'Tệp PDF này không có chữ để đọc, có thể là bản quét hoặc ảnh chụp trang giấy.',PDF_TOO_HEAVY:'Tệp PDF này quá nặng nên Vang đã dừng đọc. Hãy tách thành vài tệp nhỏ hơn.',EPUB_LOCKED:'Sách này có khóa bản quyền (DRM) nên app không đọc được.',DOCX_TOO_LARGE:'Tệp quá lớn: phần chữ vượt 10 MB.',TEXT_FILE_TOO_LARGE:'Tệp quá lớn: phần chữ vượt 10 MB.',UNSUPPORTED_TEXT:'Định dạng tệp không được hỗ trợ.',UTF8_REQUIRED:'Tệp cần mã hóa UTF-8. Trong Notepad, chọn Lưu thành và đặt Mã hóa là UTF-8 rồi mở lại.',FILE_IN_USE:'Không ghi đè được tệp này: tệp đang mở trong chương trình khác hoặc chỉ cho đọc. Hãy đóng chương trình đó rồi lưu lại, hoặc chọn tên khác.',NO_RECORDING:'Bản thu không còn. Hãy thu lại.',NOT_FOUND:'Không tìm thấy tệp đã lưu: tệp đã bị chuyển hoặc xóa.',INVALID_JOB_STATE:'Việc này đã được chạy lại hoặc đã xong nên không cần thử lại. Danh sách đã được làm mới.',INVALID_NAME:'Tên quá dài. Hãy rút gọn còn dưới 170 ký tự rồi thử lại.','INVALID_SETTINGS: dictionary':'Cách đọc quá dài: mỗi từ gốc và cách đọc cần dưới 170 ký tự.',INVALID_MEDIA:'Không đọc được âm thanh trong tệp này: tệp bị hỏng, không có âm thanh hoặc ghép từ các phần khác tần số lấy mẫu hay số kênh. Nếu tệp vẫn nghe được trong trình phát, hãy chuyển sang WAV rồi thử lại.'};
const bytes=(text:string)=>new TextEncoder().encode(text).length; // the host's name and dictionary limits are in bytes
const known=(e:unknown)=>Object.keys(ERRORS).find(k=>String(e).startsWith(k));
const friendly=(e:unknown)=>{const m=jobError(String(e));return m===String(e)?e:Error(m);};
/** A bare error of Windows, in its own language with the number at the end: a full disk, or a file, folder or drive that is not there. */
const systemError=(e:string)=>{const n=/^(?:i\/o error: )?[^:]*\(os error (\d+)\)$/.exec(e)?.[1]??'';return ['39','112'].includes(n)?'Ổ đĩa đã đầy. Hãy dọn bớt rồi thử lại.':['2','3','21','433','1167'].includes(n)?'Không tìm thấy tệp hoặc thư mục. Có thể nó đã bị chuyển hoặc xóa, hoặc ổ đĩa đã được rút ra.':undefined;};
/** True when the text has Vietnamese letters, so the worker wrote it for the user. */
export const vietnamese=(s:string)=>/[đĐ\u0300-\u036f]/.test(s.normalize('NFD'));
const stripCode=(error:string)=>{const m=/^[A-Z][A-Z0-9_]+: ([\s\S]*)$/.exec(error)?.[1];return m&&vietnamese(m)?m:error;};
const RENDER_MEDIA='Không đọc được một tệp âm thanh của dự án (bản đọc hoặc nhạc nền đã tách) nên chưa lưu được. Hãy tạo lại giọng cho đoạn bị lỗi hoặc tách lại nhạc nền rồi lưu lại.';
const WORKER_AUDIO='Đoạn này đọc ra toàn im lặng. Hãy sửa chữ của đoạn (bỏ ký hiệu lạ) rồi tạo lại.',WORKER_VOICE='Không tìm thấy tệp âm thanh mẫu của giọng nhân bản này: tệp đã bị chuyển hoặc xóa. Hãy thêm lại giọng từ một tệp mẫu.',WORKER_MEDIA='Không tìm thấy tệp âm thanh hoặc video đã chọn: tệp đã bị chuyển hoặc xóa. Hãy chọn lại tệp rồi thử lại.',WORKER_TEXT='Đoạn này trống hoặc dài quá 100.000 ký tự. Hãy nhập nội dung hoặc chia đoạn ngắn hơn rồi tạo lại.';
/** Also for a sound file both workers fail to open: a sample in a format no one converted (an older version's job, a damaged file). */
const WORKER_SAMPLE='Không đọc được tiếng trong tệp mẫu của giọng này: tệp bị hỏng hoặc không có âm thanh. Hãy thêm lại giọng từ một tệp khác.';
const WORKER_UNMADE='Chưa lấy được tiếng từ bản thu. Hãy xem ổ đĩa còn chỗ không rồi thử lại. Nếu vẫn lỗi, hãy cài lại Vang.';
/** A voice the user deleted, still named by a segment. */
const WORKER_NO_VOICE='Giọng của đoạn này đã bị xóa. Hãy chọn giọng khác rồi tạo lại.';
/** The Vietnamese text for the English `CODE: message` the native and Python workers fail with, for any job kind; undefined for every other error. */
/** What a voice reads with after its making failed or was cancelled. */
export const FIT_ENDED='Vang đọc bằng giọng đang có.';
const FIT_AUDIO='Không bản thu nào nghe được. Hãy thêm bản thu khác.';
const workerError=(error:string,kind?:string)=>kind==='voice_fit'&&/^INVALID_AUDIO(:|$)/.test(error)?FIT_AUDIO:/Voice '.+' not found\. Available/.test(error)?WORKER_NO_VOICE:/^INVALID_AUDIO(:|$)/.test(error)?WORKER_AUDIO:/^(INPUT_MISSING: Reference voice file is missing\.|ASSET_NOT_FOUND)/.test(error)?WORKER_VOICE:/^INPUT_MISSING(:|$)/.test(error)?WORKER_MEDIA:error.startsWith('INVALID_TEXT: Supply non-empty text')?WORKER_TEXT:error.startsWith('SAMPLE_NOT_MADE:')?WORKER_UNMADE:/^(SAMPLE_UNREADABLE:|WORKER_ERROR: LibsndfileError)/.test(error)?WORKER_SAMPLE:undefined;
/** Asks yes or no. In the desktop app the dialog plugin replaces window.confirm with an async one that can also fail, so nothing else may call it: only a real "yes" is true. */
export const askUser=async(text:string):Promise<boolean>=>await window.confirm(text)===true;
/** A failed job's `CODE: message` as the short Vietnamese message for its code, else the message alone when it is Vietnamese (the worker wrote it for the user), else as it is (the INVALID_MEDIA text
 * describes the STT decode; separate gets the code from probe for other reasons, and a render job gets RENDER_MEDIA for INVALID_MEDIA and NO_AUDIO). */
export const jobError=(error:string,kind?:string)=>{if(kind==='render'&&/^(INVALID_MEDIA|NO_AUDIO)(:|$)/.test(error))return RENDER_MEDIA;const mapped=workerError(error,kind);if(mapped)return mapped;const code=known(error);if(code)return ERRORS[code];return stripCode(error);};
/** The queue row's text for a failed job: transcription and render go through jobError, any other job gets the worker mapping, else loses its `CODE: ` prefix when the rest is Vietnamese. */
export const rowError=(error:string,kind:string)=>kind==='stt'||kind==='render'?jobError(error,kind):workerError(error,kind)??stripCode(error);
/** A rejected `play()` as the Vietnamese message to show, or null for an AbortError: a pause or a new source interrupted it, nothing failed. */
export const playError=(e:unknown):string|null=>{const name=(e as Error|null)?.name??String(e);return name==='AbortError'?null:name==='NotSupportedError'?'Không phát được âm thanh này: tệp không còn hoặc định dạng không được hỗ trợ.':name==='NotAllowedError'?'Vang chưa được phép phát âm thanh. Bấm phát lại một lần nữa.':name==='EncodingError'?'Không đọc được âm thanh của đoạn này: tệp có thể bị hỏng hoặc chưa ghi xong. Hãy tạo lại giọng.':`Không phát được âm thanh (${name}).`;};
export async function call<T>(command:string,args:Record<string,unknown>={}):Promise<T>{
 if(desktop)return invoke<T>(command,args).catch(e=>{throw !command.startsWith('update_')/* has its own words for these */&&systemError(String(e))||friendly(e);});
 const list=projects();let result:unknown;
 switch(command){
 case 'list_projects':result=list.map(({id,name,updated_at,revision}):ProjectSummary=>({id,name,updated_at,revision}));break;
 case 'create_project':{if(!String(args.name).trim()||bytes(String(args.name))>512)throw friendly('INVALID_NAME');const p:Project={id:uid(),name:String(args.name),updated_at:new Date().toISOString(),revision:0,segments:[],transcript:[],dictionary:{},source_asset_id:null};persist([p,...list]);result=p;break;}
 case 'load_project':result=list.find(x=>x.id===args.id);if(!result)throw Error('Dự án không còn tồn tại');break;
 case 'save_project':{const p=args.project as Project;if(bytes(p.name)>512)throw friendly('INVALID_NAME');const old=list.find(x=>x.id===p.id);if(old&&old.revision!==p.revision)throw Error('Dự án đã thay đổi. Tải lại trước khi lưu.');const next={...p,revision:p.revision+1,updated_at:new Date().toISOString()};persist([next,...list.filter(x=>x.id!==p.id)]);result=next;break;}
 case 'get_settings':try{result={dictionary:{},...JSON.parse(localStorage.getItem(SETTINGS_KEY)||'{}')};}catch{result={dictionary:{}};}break;
 case 'save_settings':{const dictionary=(args.settings as AppSettings)?.dictionary;if(!dictionary||typeof dictionary!=='object'||Array.isArray(dictionary)||Object.keys(dictionary).length>5000||Object.entries(dictionary).some(([k,v])=>!k||typeof v!=='string'||bytes(k)>512||bytes(v)>512))throw friendly('INVALID_SETTINGS: dictionary');const engines=(args.settings as AppSettings).worker_engines;if(engines!==undefined&&(!engines||typeof engines!=='object'||Object.values(engines).some(v=>v!=='auto'&&v!=='python')))throw Error('INVALID_SETTINGS: worker_engines');const old=(()=>{try{return JSON.parse(localStorage.getItem(SETTINGS_KEY)||'{}');}catch{return {};}})();const worker_engines=engines??old.worker_engines,{hotkey=old.hotkey,background=old.background,autostart=old.autostart,keep_reader=old.keep_reader}=args.settings as AppSettings;result={dictionary,...(worker_engines?{worker_engines}:{}),...(hotkey===undefined?{}:{hotkey}),...(background===undefined?{}:{background}),...(autostart===undefined?{}:{autostart}),...(keep_reader===undefined?{}:{keep_reader})};localStorage.setItem(SETTINGS_KEY,JSON.stringify(result));break;}
 case 'delete_project':persist(list.filter(x=>x.id!==args.id));break;
 case 'list_jobs':case 'list_models':result=[];break;
 case 'list_voices':result=[] satisfies Voice[];break;
 case 'runtime_status':result={python_ready:false,ffmpeg_ready:false,worker_ready:false,native_worker_ready:false,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,total_memory_mb:null,message:'Bản xem thử trong trình duyệt. Cần bản cài trên Windows để tạo giọng và chép lời.'};break;
 // The preview has no update feed; browser tests stage one under this key and read back what install was asked to do.
 case 'update_check':case 'update_download':{const staged=localStorage.getItem('thanh-am-preview-update');if(!staged&&command==='update_download')throw Error('NO_UPDATE');result=staged?JSON.parse(staged):null;break;}
 case 'update_install':localStorage.setItem('thanh-am-preview-installed',JSON.stringify(args));break;
 case 'update_last_install':case 'update_stop':result=null;break;
 default:throw Error('Việc này cần bản cài trên Windows.');
 }return result as T;
}
/** The sound of a take while it is made: `onSound` gets it bit by bit and an empty bit once the take is there. False when the job is over already. */
export const hearTake=(jobId:string,onSound:(wav:ArrayBuffer)=>void)=>invoke<boolean>('hear_take',{jobId,onAudio:new Channel<ArrayBuffer>(onSound)});
export const mediaUrl=(path:string)=>desktop?convertFileSrc(path):path;
const VOICE_FILE=[{name:'Tệp giọng của Vang',extensions:['vangvoice']}];
export async function pickFiles(kind:'text'|'audio'|'csv'|'image'|'voice',multiple=false):Promise<string[]>{
 if(!desktop)throw Error('Chọn tệp từ máy cần bản cài trên Windows.');
 const result=await open({multiple,filters:kind==='text'?[{name:'Văn bản, Word, PDF, sách EPUB & phụ đề',extensions:['txt','docx','pdf','epub','srt','vtt']}]:kind==='csv'?[{name:'Bảng CSV',extensions:['csv']}]:kind==='image'?[{name:'Ảnh JPEG hoặc PNG',extensions:['jpg','jpeg','png']}]:kind==='voice'?VOICE_FILE:[{name:'Âm thanh và video',extensions:['wav','mp3','m4a','aac','flac','ogg','opus','wma','aiff','mp4','mkv','webm','mov']}]});return result?Array.isArray(result)?result:[result]:[];
}
/** Content of one CSV the user picks, or null when cancelled. The browser preview has no file paths, so it reads through a file input. */
export async function openCsv():Promise<string|null>{
 if(desktop){const [path]=await pickFiles('csv');return path?call<string>('read_text_file',{path}).catch(e=>{throw e instanceof Error&&e.message===ERRORS.UTF8_REQUIRED?Error(UTF8_HINT):e;}):null;}
 return new Promise((resolve,reject)=>{const input=Object.assign(document.createElement('input'),{type:'file',accept:'.csv,text/csv'});input.addEventListener('change',()=>{const file=input.files?.[0];if(file)file.text().then(resolve,reject);else resolve(null);});input.addEventListener('cancel',()=>resolve(null));input.click();});
}
/** True when a file was saved or handed to the browser, false when the dialog was cancelled. */
export async function saveText(name:string,content:string):Promise<boolean>{
 if(!desktop){const url=URL.createObjectURL(new Blob([content],{type:'text/plain;charset=utf-8'}));const a=document.createElement('a');a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);return true;}
 const path=await save({defaultPath:name,filters:[{name:'Văn bản',extensions:[name.split('.').pop()!]}]});if(!path)return false;await call('export_text',{path,content});announceSaved(path);return true;
}
export async function saveDiagnostics():Promise<void>{
 if(!desktop){await saveText('vang-chan-doan.txt','Bản xem thử trong trình duyệt: chưa có nhật ký chẩn đoán.');return;}
 const path=await save({defaultPath:'vang-chan-doan.txt',filters:[{name:'Văn bản',extensions:['txt']}]});if(path){await call('export_diagnostics',{path});announceSaved(path);}
}
/** Asks where to save an audio file of `format`. Null when cancelled. */
export const pickAudioPath=(format:string,name='vang'):Promise<string|null>=>save({defaultPath:`${name}.${format}`,filters:[{name:format==='mp4'?'Video':'Âm thanh',extensions:[format]}]});
/** Saves one of the user's own voices as a file for another computer. False when cancelled. */
export async function saveVoice(v:Voice):Promise<boolean>{const path=await save({defaultPath:`${fileName(v.name)}.vangvoice`,filters:VOICE_FILE});if(!path)return false;await call('export_voice',{id:v.id,path});announceSaved(path);return true;}
/** Copies a rendered audio asset to `path` and tells the app, which offers to show it in Explorer. */
export async function saveAudio(assetId:string,path:string):Promise<void>{await call('export_asset',{assetId,path});announceSaved(path);}
/** Asks for a folder and copies each audio asset there as `file`, leaving a file that already exists alone; a file that fails is reported and the rest still go on. Null when cancelled. */
export async function saveAudioFiles(items:{assetId:string;file:string}[]):Promise<{saved:number;skipped:string[];failed:{file:string;error:string}[]}|null>{
 if(!desktop)throw Error('Lưu tệp cần bản cài trên Windows.');
 const dir=await open({directory:true});if(typeof dir!=='string')return null;
 const base=dir.replace(/[\\/]$/,'')+(dir.includes('\\')?'\\':'/'),skipped:string[]=[],failed:{file:string;error:string}[]=[];let saved=0;
 for(const {assetId,file} of items){try{if(await call<boolean>('export_asset_new',{assetId,path:base+file}))saved++;else skipped.push(file);}catch(e){failed.push({file,error:String(e instanceof Error?e.message:e)});}}
 return {saved,skipped,failed};
}
