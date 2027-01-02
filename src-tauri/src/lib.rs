pub mod store;
pub mod runtime;
pub mod cli;
pub mod cover;
pub mod mcp;
pub mod pack;
pub mod pdf;
pub mod engine;
pub mod docx;
pub mod epub;
pub mod fitted;
pub mod oldfont;
pub mod titlebar;
pub mod read;
pub mod record;
pub mod script;
#[cfg(windows)] pub mod selection;
pub mod update;
pub mod voicefile;
#[cfg(windows)] pub mod single_instance;
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},sync::{Arc,atomic::Ordering}};
use tauri::{Manager,State};
use store::{Store,Result};
use runtime::Runtime;
pub struct AppState {store:Arc<Store>,runtime:Arc<Runtime>}

// `(async)` runs a command on Tauri's thread pool: a plain sync command runs on the main thread, which also drives the window.
#[tauri::command(async)] fn list_projects(s:State<AppState>)->Result<Vec<Value>>{s.store.list_projects()}
#[tauri::command(async)] fn create_project(name:String,s:State<AppState>)->Result<Value>{s.store.create_project(&name)}
#[tauri::command(async)] fn load_project(id:String,s:State<AppState>)->Result<Value>{s.store.load_project(&id)}
#[tauri::command(async)] fn save_project(project:Value,s:State<AppState>)->Result<Value>{s.store.save_project(project)}
#[tauri::command(async)] fn delete_project(id:String,s:State<AppState>)->Result<()>{s.store.delete_project(&id)}
#[tauri::command(async)] fn list_project_versions(project_id:String,s:State<AppState>)->Result<Vec<Value>>{s.store.list_versions(&project_id)}
#[tauri::command(async)] fn restore_project_version(project_id:String,version_id:String,revision:i64,s:State<AppState>)->Result<Value>{s.store.restore_version(&project_id,&version_id,revision)}
#[tauri::command(async)] fn get_settings(s:State<AppState>)->Result<Value>{s.store.settings()}
#[tauri::command(async)] fn save_settings(settings:Value,app:tauri::AppHandle,s:State<AppState>)->Result<Value>{let key=["hotkey","background","autostart"].iter().any(|k|!settings[*k].is_null());let asked=settings["autostart"]==true;let new=s.store.save_settings(settings)?;let stays=s.runtime.apply(&new);if stays{s.runtime.warm(&s.store);}read::keep(&app,stays);/* The same key again too: it may be free by now. */if key{read::apply(&app,&new);read::autostart(&new,asked)?;}Ok(new)}
#[tauri::command(async)] fn list_jobs(s:State<AppState>)->Result<Vec<Value>>{s.store.list_jobs()}
#[tauri::command(async)] fn enqueue_job(kind:String,project_id:Option<String>,payload:Value,s:State<AppState>)->Result<Value>{
 if kind=="tts" {let pid=project_id.as_deref().ok_or("PROJECT_REQUIRED")?;let p=s.store.load_project(pid)?;if !p["segments"].as_array().ok_or("INVALID_SEGMENTS")?.iter().any(|seg|seg["id"]==payload["segment_id"]){return Err("SEGMENT_NOT_FOUND".into())}}
 let j=s.store.enqueue(&kind,project_id.as_deref(),payload)?;s.runtime.wake();Ok(j)
}
/// The sound of a take while it is made: see `Runtime::hear`.
#[tauri::command(async)] fn hear_take(job_id:String,on_audio:tauri::ipc::Channel<tauri::ipc::Response>,s:State<AppState>)->Result<bool>{s.runtime.hear(&s.store,&job_id,Box::new(move|wav|{let _=on_audio.send(tauri::ipc::Response::new(wav));}))}
#[tauri::command(async)] fn cancel_queued(s:State<AppState>)->Result<usize>{s.store.cancel_queued()}
#[tauri::command(async)] fn cancel_job(id:String,s:State<AppState>)->Result<Value>{s.store.cancel(&id)}
#[tauri::command(async)] fn retry_job(id:String,s:State<AppState>)->Result<Value>{if let Some(m)=s.store.job(&id)?["payload"]["model_id"].as_str(){not_in_cli(m)?;}let j=s.store.retry(&id)?;s.runtime.wake();Ok(j)}
#[tauri::command(async)] fn runtime_status(s:State<AppState>)->Value{let mut v=s.runtime.status();v["reader_stays"]=json!(s.store.settings().is_ok_and(|x|runtime::reader_stays(&x)));v["fallback_count"]=json!(engine::fallback_count(&s.store.root));v}
/// One UTF-8 text file with the settings, both worker logs, the startup error log and the version-write error log, for a bug report.
#[tauri::command(async)] fn export_diagnostics(path:String,s:State<AppState>)->Result<()>{let p=Path::new(&path);if !p.is_absolute()||p.extension().and_then(|e|e.to_str()).unwrap_or("").to_lowercase()!="txt"{return Err("UNSUPPORTED_TEXT".into())}let text=s.store.diagnostics()?;save_over(p,|f|std::fs::write(f,&text)).map_err(|e|e.to_string())}
#[tauri::command(async)] fn get_asset(id:String,s:State<AppState>)->Result<Value>{s.store.asset(&id)}
#[tauri::command] async fn import_asset(path:String,s:State<'_,AppState>)->Result<Value>{let store=s.store.clone();tauri::async_runtime::spawn_blocking(move||store.import_asset(Path::new(&path))).await.map_err(|e|e.to_string())?}
/// Keeps a picture from the disk as the JPEG an audiobook takes as its cover.
#[tauri::command] async fn import_cover(path:String,s:State<'_,AppState>)->Result<Value>{let (store,runtime)=(s.store.clone(),s.runtime.clone());tauri::async_runtime::spawn_blocking(move||{let p=Path::new(&path);store.keep_cover(&cover::read(p,runtime.ffmpeg().as_deref())?,&p.file_name().unwrap_or_default().to_string_lossy())}).await.map_err(|e|e.to_string())?}
#[tauri::command] async fn read_text_file(path:String,s:State<'_,AppState>)->Result<Value>{let (store,runtime)=(s.store.clone(),s.runtime.clone());tauri::async_runtime::spawn_blocking(move||{
 let d=read_text(path)?;let mut more=serde_json::Map::new();if d.old_font{more.insert("old_font".into(),json!(true));}if let Some(t)=d.title{more.insert("title".into(),json!(t));}if let Some(a)=d.author{more.insert("author".into(),json!(a));}
 // a book is opened whatever its cover is
 if let Some(a)=d.cover.and_then(|c|store.keep_cover(&cover::jpeg(c,runtime.ffmpeg().as_deref()).ok()?,"cover.jpg").ok()){more.insert("cover_asset_id".into(),a["id"].clone());}
 if more.is_empty(){return Ok(json!(d.text))}more.insert("text".into(),json!(d.text));Ok(Value::Object(more))}).await.map_err(|e|e.to_string())?}
/// The text of a document, whether it was typed for old Vietnamese fonts and has been converted (see `oldfont`), and the title, the
/// author and the cover picture (as it is in the file, not checked) of a book that names them.
#[derive(Debug,Default,PartialEq)] pub struct Document{pub text:String,pub old_font:bool,pub title:Option<String>,pub author:Option<String>,pub cover:Option<Vec<u8>>}
impl From<(String,bool)> for Document{fn from((text,old_font):(String,bool))->Self{Document{text,old_font,..Document::default()}}}
pub fn read_text(path:String)->Result<Document>{let p=Path::new(&path);let ext=p.extension().and_then(|s|s.to_str()).unwrap_or("").to_lowercase();if !["txt","srt","vtt","csv","docx","epub","pdf"].contains(&ext.as_str()){return Err("UNSUPPORTED_TEXT".into())}if std::fs::metadata(p).map_err(|e|e.to_string())?.len()>if ["docx","epub","pdf"].contains(&ext.as_str()){100_000_000}else{docx::MAX_TEXT as u64}{return Err("TEXT_FILE_TOO_LARGE".into())}if ext=="docx"{/* not its author: Word puts the name of the Windows user there */return docx::read(&std::fs::read(p).map_err(|e|e.to_string())?).map(Into::into)}if ext=="pdf"{return pdf::read(p)}if ext=="epub"{let zip=std::fs::read(p).map_err(|e|e.to_string())?;let text=epub::epub_text(&zip)?;let (title,author,cover)=epub::epub_about(&zip);return Ok(Document{text,title,author,cover,..Document::default()})}
 let old=|s:&str|if ext=="csv"{None}else{oldfont::plain(s).map(|t|(t,true).into())};
 match String::from_utf8(std::fs::read(p).map_err(|e|e.to_string())?){Ok(s)=>{let s=s.trim_start_matches('\u{feff}');Ok(old(s).unwrap_or_else(||(s.to_owned(),false).into()))}Err(e)=>old(&oldfont::windows_1252(e.as_bytes())).ok_or_else(||format!("UTF8_REQUIRED: {}",e.utf8_error()))}}
fn explorer()->PathBuf{std::env::var_os("SystemRoot").map(|r|PathBuf::from(r).join("explorer.exe")).unwrap_or_else(||"explorer.exe".into())}
/// Explorer with a saved file selected; nothing is run. Paths cannot contain `"`, so quoting is safe.
pub fn reveal_command(p:&Path)->std::process::Command{let mut c=std::process::Command::new(explorer());#[cfg(windows)]{use std::os::windows::process::CommandExt;c.raw_arg(format!("/select,\"{}\"",p.display()));}c}
#[tauri::command] fn reveal_path(path:String)->Result<()>{let p=Path::new(&path);if !p.is_absolute()||!p.is_file(){return Err("NOT_FOUND".into())}reveal_command(p).spawn().map(|_|()).map_err(|e|e.to_string())}
#[tauri::command(async)] fn export_text(path:String,content:String)->Result<()>{let p=Path::new(&path);if !["txt","srt","vtt","csv"].contains(&p.extension().and_then(|s|s.to_str()).unwrap_or("").to_lowercase().as_str()){return Err("UNSUPPORTED_TEXT".into())}save_over(p,|f|std::fs::write(f,&content)).map_err(|e|e.to_string())}
#[tauri::command] async fn export_asset(asset_id:String,path:String,s:State<'_,AppState>)->Result<()>{let a=s.store.asset(&asset_id)?;let from=PathBuf::from(a["path"].as_str().ok_or("ASSET_PATH")?);let to=PathBuf::from(path);if from.extension().map(|v|v.to_ascii_lowercase())!=to.extension().map(|v|v.to_ascii_lowercase()){return Err("FORMAT_MISMATCH: Chọn đúng định dạng đã render.".into())}if from==to{return Ok(())}tauri::async_runtime::spawn_blocking(move||save_over(&to,|f|copy_new(&from,f).map(|_|())).map_err(|e|e.to_string())).await.map_err(|e|e.to_string())?}
/// Lets `write` fill a new file beside `to`, then puts it in the place of `to`: a failure (a full disk) leaves an existing `to` as it was and no partial file.
pub fn save_over(to:&Path,write:impl FnOnce(&Path)->std::io::Result<()>)->std::io::Result<()>{let part=to.with_file_name(format!("{}.vang.part",uuid::Uuid::new_v4()));let done=write(&part).and_then(|()|std::fs::OpenOptions::new().write(true).open(&part)?.sync_all()).and_then(|()|std::fs::rename(&part,to).map_err(|e|if matches!(e.raw_os_error(),Some(5|32)){std::io::Error::other("FILE_IN_USE")}else{e}));if done.is_err(){let _=std::fs::remove_file(&part);}done}
/// Copies `from` to `to` unless `to` already exists; `Ok(false)` means it was left alone. A failed copy removes the partial `to`, so a retry does not see it as existing.
pub fn copy_new(from:&Path,to:&Path)->std::io::Result<bool>{write_new(&mut std::fs::File::open(from)?,to)}
/// Writes everything `src` yields to `to` unless `to` already exists (`Ok(false)`); a read error removes the partial `to`.
pub fn write_new(src:&mut impl std::io::Read,to:&Path)->std::io::Result<bool>{let mut out=match std::fs::OpenOptions::new().write(true).create_new(true).open(to){Ok(f)=>f,Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>return Ok(false),Err(e)=>return Err(e)};if let Err(e)=std::io::copy(src,&mut out){drop(out);let _=std::fs::remove_file(to);return Err(e)}Ok(true)}
#[tauri::command] async fn export_asset_new(asset_id:String,path:String,s:State<'_,AppState>)->Result<bool>{let a=s.store.asset(&asset_id)?;let from=PathBuf::from(a["path"].as_str().ok_or("ASSET_PATH")?);let to=PathBuf::from(path);if from.extension().map(|v|v.to_ascii_lowercase())!=to.extension().map(|v|v.to_ascii_lowercase()){return Err("FORMAT_MISMATCH: Chọn đúng định dạng đã render.".into())}tauri::async_runtime::spawn_blocking(move||copy_new(&from,&to).map_err(|e|e.to_string())).await.map_err(|e|e.to_string())?}
#[tauri::command(async)] fn list_voices(s:State<AppState>)->Result<Vec<Value>>{Ok(with_presets(s.store.list_voices()?,&s.runtime))}
/// `voices` (the user's own) and the presets of the voice list beside the worker.
pub fn with_presets(mut voices:Vec<Value>,runtime:&Runtime)->Vec<Value>{let f=runtime.worker().parent().unwrap().join("voices.json");if let Ok(data)=std::fs::read_to_string(f){if let Ok(v)=serde_json::from_str::<Value>(&data){let values=v.as_array().or_else(||v["voices"].as_array());if let Some(arr)=values {for v in arr{let id=v["id"].as_str().or(v["voice_id"].as_str()).unwrap_or("");if id.is_empty(){continue}if !voices.iter().any(|x|x["id"]==id){voices.push(json!({"id":id,"name":v["name"].as_str().unwrap_or(id),"kind":"preset","reference_asset_id":null,"consent":true,"engine_voice_id":id}));}}}}}voices}
#[tauri::command(async)] fn save_voice(voice:Value,s:State<AppState>)->Result<Value>{let v=s.store.save_voice_to_make(voice)?;s.runtime.wake();Ok(v)}
#[tauri::command(async)] fn delete_voice(id:String,s:State<AppState>)->Result<()>{s.store.delete_voice(&id)}
/// One of the user's own voices as a file for another computer, and what such a file holds, for the form of a new voice (`voicefile`).
#[tauri::command] async fn export_voice(id:String,path:String,s:State<'_,AppState>)->Result<()>{let store=s.store.clone();tauri::async_runtime::spawn_blocking(move||voicefile::export(&store,&id,Path::new(&path))).await.map_err(|e|e.to_string())?}
#[tauri::command] async fn import_voice(path:String,s:State<'_,AppState>)->Result<Value>{let store=s.store.clone();tauri::async_runtime::spawn_blocking(move||voicefile::import(&store,Path::new(&path))).await.map_err(|e|e.to_string())?}
/// Whether the recordings of one voice sound like one person, and which one to read from (`Runtime::match_recordings`).
#[tauri::command(async)] fn match_recordings(asset_ids:Vec<String>,s:State<AppState>)->Result<Value>{s.runtime.match_recordings(&s.store,&asset_ids)}
pub fn model_description(engine:&str)->&'static str{match engine{"tts"=>"TTS tiếng Việt • CPU ONNX • local","separation"=>"Tách giọng nói khỏi nhạc nền • CPU PyTorch • local","runtime"=>"Python và PyTorch để tách nhạc nền • tải một lần • local",_=>"Nhận dạng giọng nói • CPU INT8 • local"}}
#[tauri::command(async)] fn list_models(s:State<AppState>)->Vec<Value>{models(&s.store.root,&s.runtime)}
/// Every model of the registry and whether the data folder `root` holds it.
pub fn models(root:&Path,runtime:&Runtime)->Vec<Value>{let models_json=runtime.worker().parent().unwrap().join("models.json");let registry=std::fs::read_to_string(&models_json).ok().and_then(|v|serde_json::from_str::<Value>(&v).ok()).unwrap_or(Value::Null);let entries=registry["models"].as_array().cloned().unwrap_or_default();runtime::MODELS.iter().map(|(id,name,engine,license)|{let marker=root.join("models").join(id).join("installed.json");let revision=entries.iter().find(|m|m["id"]==*id).and_then(|m|m["revision"].as_str()).unwrap_or("manifest-pinned");json!({"id":id,"name":name,"engine":engine,"kind":entries.iter().find(|m|m["id"]==*id).and_then(|m|m["kind"].as_str()).unwrap_or("model"),"installed":if *id==pack::PACK_ID{pack::installed(root,&models_json)}else{marker.is_file()},"revision":revision,"license":license,"description":model_description(engine)})}).collect()}
fn not_in_cli(model:&str)->Result<()>{if cli::downloading(model){Err("MODEL_BUSY".into())}else{Ok(())}}
#[tauri::command] fn download_model(id:String,license_accepted:Option<bool>,s:State<AppState>)->Result<Value>{if !runtime::MODELS.iter().any(|m|m.0==id){return Err("INVALID_MODEL".into())}for j in s.store.list_jobs()?{if j["kind"]=="model_download"&&j["payload"]["model_id"]==id&&["queued","running"].contains(&j["status"].as_str().unwrap_or("")){return Ok(j)}}not_in_cli(&id)?;s.store.enqueue("model_download",None,pack::download_payload(&s.store.root,&s.runtime.worker().with_file_name("models.json"),&id,license_accepted==Some(true))?)}

/// For the start only: a panic (Tauri turns a failed setup into one) is appended to `<dir>/startup-errors.log`, and one on the thread
/// that made the hook is also shown by `notify`, as the windowed build has no console.
pub fn startup_hook(dir:PathBuf,notify:impl Fn(&str)+Send+Sync+'static)->Box<dyn Fn(&std::panic::PanicHookInfo)+Send+Sync>{let main=std::thread::current().id();Box::new(move|i|{
 // The user gets the error without Tauri's English wrapper (tauri 2.12 app.rs/error.rs); the log keeps it.
 use std::io::Write;let log=dir.join(engine::STARTUP_LOG);let err=i.payload_as_str().unwrap_or("panic").trim_start_matches("Failed to setup app: error encountered during setup hook: ").trim_end_matches('.');
 let line=format!("{} {} {}\n",chrono::Local::now().to_rfc3339(),env!("CARGO_PKG_VERSION"),i.to_string().replace('\n'," "));
 let saved=std::fs::create_dir_all(&dir).and_then(|_|std::fs::OpenOptions::new().create(true).append(true).open(&log)).and_then(|mut f|f.write_all(line.as_bytes()));
 if std::thread::current().id()!=main{return}
 notify(&match saved{Ok(())=>format!("Vang không khởi động được: {err}.\n\nChi tiết đã ghi vào {}.",log.display()),Err(e)=>format!("Vang không khởi động được: {err}.\n\nKhông ghi được nhật ký vào {}: {e}.",log.display())});
})}
#[cfg(windows)] fn message_box(text:&str){use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW,MB_ICONERROR,MB_OK,MB_SETFOREGROUND};let w=|s:&str|s.encode_utf16().chain([0]).collect::<Vec<u16>>();unsafe{MessageBoxW(std::ptr::null_mut(),w(text).as_ptr(),w("Vang").as_ptr(),MB_OK|MB_ICONERROR|MB_SETFOREGROUND);}}
#[cfg(not(windows))] fn message_box(_:&str){}

/// For the start only: ends the process when Windows ends its windows (an installer, an uninstall, signing out). Until setup has returned, tao
/// has no free event handler and panics on that message, and the error box of `startup_hook` then held the uninstaller for 30 seconds. Nothing needs saving yet: jobs start
/// with the window. Watches the windows of the calling thread until the returned function is called.
#[cfg(windows)] pub fn end_with_session()->impl FnOnce(){
 use windows_sys::Win32::{Foundation::{LPARAM,LRESULT,WPARAM},System::Threading::GetCurrentThreadId,UI::WindowsAndMessaging::{CallNextHookEx,SetWindowsHookExW,UnhookWindowsHookEx,CWPSTRUCT,HC_ACTION,WH_CALLWNDPROC,WM_ENDSESSION}};
 unsafe extern "system" fn watch(code:i32,w:WPARAM,l:LPARAM)->LRESULT{unsafe{
  if code==HC_ACTION as i32{let m=&*(l as *const CWPSTRUCT);if m.message==WM_ENDSESSION&&m.wParam!=0{std::process::exit(0)}}
  CallNextHookEx(std::ptr::null_mut(),code,w,l)
 }}
 let hook=unsafe{SetWindowsHookExW(WH_CALLWNDPROC,Some(watch),std::ptr::null_mut(),GetCurrentThreadId())};
 move||if !hook.is_null(){unsafe{UnhookWindowsHookEx(hook);}}
}
#[cfg(not(windows))] pub fn end_with_session()->impl FnOnce(){||{}}

/// Tauri's default WebView2 flags, sound without a click first (the reader window never gets one), and an opt-in localhost DevTools port for
/// the packaged acceptance harness (some WebView2 runtimes ignore WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS). Every window must use the same ones:
/// WebView2 refuses a second set on one data folder.
fn browser_args()->String{
 let mut args="--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required".to_string();
 if let Some(port)=std::env::var("VANG_E2E_CDP_PORT").ok().and_then(|p|p.parse::<u16>().ok()){args+=&format!(" --remote-debugging-port={port}");}
 args
}

pub fn run() {
 let ctx=tauri::generate_context!();
 // Before the plugin, whose own wait on a hung first instance is 10 s and silent.
 #[cfg(windows)] single_instance::exit_if_unresponsive(&ctx.config().identifier);
 // Until RunEvent::Ready; the default hook runs first so a debug build still prints the panic.
 let (default,hook)=(std::panic::take_hook(),startup_hook(std::env::var_os("LOCALAPPDATA").filter(|v|!v.is_empty()).map_or_else(std::env::temp_dir,PathBuf::from).join(&ctx.config().identifier),message_box));
 std::panic::set_hook(Box::new(move|i|{default(i);hook(i)}));let mut started=Some(end_with_session());
 // First, so a second launch exits in plugin init, before `.setup` opens the store (which would mark the first instance's running jobs interrupted).
 // No `unwrap`: a forwarded launch can arrive before `.setup` has built the window.
 let app=tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app,args,_|if !read::starts_hidden(&args){read::show_main(app)})).plugin(tauri_plugin_notification::init()).plugin(tauri_plugin_dialog::init()).plugin(tauri_plugin_updater::Builder::new().build()).manage(update::Updates::default()).manage(read::Reader::default()).manage(record::Recorder::default()).on_page_load(|page,load|if page.label()=="main"&&load.event()==tauri::webview::PageLoadEvent::Started{page.state::<record::Recorder>().page_left()}).on_menu_event(read::menu).on_window_event(|w,e|if matches!(e,tauri::WindowEvent::Destroyed){read::window_gone(w.app_handle(),w.label())}).setup(|app|{
  let root=app.path().app_local_data_dir()?;
  let resource=app.path().resource_dir()?;
  let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned();
  let store=Arc::new(Store::open(&root).map_err(std::io::Error::other)?);
  let runtime=Arc::new(Runtime::new(resource,source));
  app.manage(AppState{store:store.clone(),runtime:runtime.clone()});
  #[cfg(windows)] single_instance::end_orphaned_webview(&root.join("EBWebView"));
  let mut window=tauri::WebviewWindowBuilder::from_config(app.handle(),&app.config().app.windows[0])?.additional_browser_args(&browser_args());
  if titlebar::system_dark(){window=window.background_color(titlebar::DARK_GROUND);}
  // Started by Windows: no window until the tray icon is clicked. Without the icon there would be no way to it.
  // An update that reopens Vang passes the old arguments on: there the window is expected.
  let hidden=read::starts_hidden(&std::env::args().collect::<Vec<_>>())&&!root.join("updates").join("installing").exists()&&store.settings().is_ok_and(|v|read::stays(&v));
  if hidden{window=window.visible(false);}
  window.build()?;if read::WANTED.load(Ordering::Relaxed){read::show_main(app.handle());}
  // Jobs start once the window is up, so none runs unseen behind a failed start's error box.
  runtime.clone().start(store.clone());
  // The voice is loaded before the first press of the key, and its window made, but not while Windows or the page still starts.
  {let (store,handle)=(store.clone(),app.handle().clone());std::thread::spawn(move||{let stays=||store.settings().is_ok_and(|v|runtime.apply(&v));
   if stays(){std::thread::sleep(std::time::Duration::from_secs(if hidden{20}else{2}));let stays=stays();if stays{runtime.warm(&store);}read::keep(&handle,stays);}});}
  // The key can wait for its registration; the window cannot.
  let handle=app.handle().clone();std::thread::spawn(move||if let Ok(v)=store.settings(){read::apply(&handle,&v);if hidden&&handle.tray_by_id("vang").is_none(){read::show_main(&handle);}let _=read::autostart(&v,false);});Ok(())
 }).invoke_handler(tauri::generate_handler![list_projects,create_project,load_project,save_project,delete_project,list_project_versions,restore_project_version,get_settings,save_settings,list_jobs,enqueue_job,hear_take,cancel_queued,cancel_job,retry_job,runtime_status,export_diagnostics,read_text_file,import_asset,import_cover,get_asset,list_models,download_model,export_text,export_asset,export_asset_new,list_voices,save_voice,match_recordings,delete_voice,export_voice,import_voice,reveal_path,update::update_check,update::update_download,update::update_stop,update::update_install,update::update_last_install,titlebar::set_titlebar,read::read_active,read::read_take,read::read_speak,read::read_place,read::read_done,read::read_close,record::record_start,record::record_stop,record::record_drop,record::record_audio,record::record_keep,record::open_mic_settings]).build(ctx).expect("Khởi tạo Vang");
 app.run(move|handle,event|match event{tauri::RunEvent::Ready=>{drop(std::panic::take_hook());if let Some(f)=started.take(){f()}},tauri::RunEvent::Exit=>{handle.state::<AppState>().runtime.shutdown.store(true,Ordering::Relaxed);std::thread::sleep(std::time::Duration::from_millis(250));},_=>{}});
}
