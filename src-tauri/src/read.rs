//! Reading what is selected in any application: the system-wide key, the small window that shows the sentence being read, and the tray
//! icon that keeps the key working while the main window is closed. What is read never reaches the database or a log.
use crate::{store::Result,AppState};
use serde_json::Value;
use std::sync::{mpsc,Arc,Mutex,atomic::{AtomicBool,AtomicU64,Ordering}};
use tauri::{ipc::{Channel,Response},AppHandle,Emitter,Manager,PhysicalPosition,PhysicalSize,State};

/// Free in Word, which has most of the Ctrl+Alt letters itself (D puts in an endnote).
pub const DEFAULT_HOTKEY:&str="Ctrl+Alt+G";
const WINDOW:&str="reader";
/// The reader window in CSS pixels; keep it equal to `.reader` in styles.css.
const SIZE:(f64,f64)=(460.0,84.0);

/// `Ctrl+Alt+G` as `RegisterHotKey` wants it (modifiers, virtual key). Two modifiers and a letter or digit, or a function key: anything less
/// would take a key away from every other application. F12 belongs to the debugger, Alt+F4 closes windows.
pub fn parse_hotkey(text:&str)->Option<(u32,u32)>{
 let mut parts:Vec<&str>=text.split('+').collect();let key=parts.pop()?;let mut mods=0;
 for p in &parts{let m=match *p{"Ctrl"=>2,"Alt"=>1,"Shift"=>4,_=>return None};if mods&m!=0{return None}mods|=m;}
 match key.as_bytes(){
  [c@(b'A'..=b'Z'|b'0'..=b'9')] if parts.len()>1=>Some((mods,*c as u32)),
  [b'F',rest@..] if !rest.starts_with(b"0")=>{let n:u32=key[1..].parse().ok().filter(|n|(1..=24).contains(n)&&*n!=12)?;(!(n==4&&mods&1!=0)).then_some((mods,0x6f+n))}
  _=>None}
}
/// The key in the settings: absent means the default, empty means off.
pub fn hotkey_of(settings:&Value)->&str{settings["hotkey"].as_str().unwrap_or(DEFAULT_HOTKEY)}
/// Vang stays open without its window, behind the icon beside the clock.
pub fn stays(settings:&Value)->bool{settings["background"]==true&&!hotkey_of(settings).is_empty()}

const HIDDEN:&str="--background";
pub fn starts_hidden(args:&[String])->bool{args.iter().skip(1).any(|a|a==HIDDEN)}
/// What Windows runs at sign-in: this program, quoted, without a window.
fn run_line(exe:&std::path::Path)->String{format!("\"{}\" {HIDDEN}",exe.display())}
/// The program an entry of Windows' list starts, when it is written the way Vang writes it.
fn entry_exe(line:&str)->Option<&std::path::Path>{line.strip_prefix('"')?.split_once('"').map(|(exe,_)|std::path::Path::new(exe))}
/// What to do with the entry: write it (true), delete it (false) or leave it. One of another copy that still exists is replaced only when the
/// user has just asked for it.
fn entry_change(now:Option<&str>,line:&str,on:bool,asked:bool)->Option<bool>{
 let Some(now)=now else{return on.then_some(true)};
 let mine=now.to_lowercase()==line.to_lowercase();let free=mine||entry_exe(now).is_some_and(|exe|!exe.exists());
 if on{(!mine&&(asked||free)).then_some(true)}else{free.then_some(false)}
}
/// Adds Vang to the programs that start with Windows, or takes it out; at every start too, because an installer that removes the old version
/// first takes the entry with it. `asked`: the user has just turned it on, which also lifts "disabled" in Task Manager. That is a mark of its own
/// beside the entry, so nothing else here undoes it. The uninstaller deletes the value `Vang` by itself.
#[cfg(windows)] pub fn autostart(settings:&Value,asked:bool)->Result<()>{
 use windows_sys::Win32::{Foundation::ERROR_FILE_NOT_FOUND,System::Registry::*};
 let wide=|s:&str|s.encode_utf16().chain([0]).collect::<Vec<u16>>();let (key,name)=(wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),wide("Vang"));
 let line=run_line(&std::env::current_exe().map_err(|e|e.to_string())?);let on=settings["autostart"]==true&&stays(settings);
 let now={let mut buf=[0u16;2048];let mut size=std::mem::size_of_val(&buf) as u32;
  let ok=unsafe{RegGetValueW(HKEY_CURRENT_USER,key.as_ptr(),name.as_ptr(),RRF_RT_REG_SZ,std::ptr::null_mut(),buf.as_mut_ptr().cast(),&mut size)}==0;
  ok.then(||String::from_utf16_lossy(&buf[..(size as usize/2).saturating_sub(1)]))};
 let done=|code|if code==0||code==ERROR_FILE_NOT_FOUND{Ok(())}else{Err(format!("AUTOSTART: {}",std::io::Error::from_raw_os_error(code as i32)))};
 match entry_change(now.as_deref(),&line,on,asked){
  Some(true)=>{let v=wide(&line);done(unsafe{RegSetKeyValueW(HKEY_CURRENT_USER,key.as_ptr(),name.as_ptr(),REG_SZ,v.as_ptr().cast(),(v.len()*2) as u32)})?}
  Some(false)=>done(unsafe{RegDeleteKeyValueW(HKEY_CURRENT_USER,key.as_ptr(),name.as_ptr())})?,
  None=>{}}
 if on&&asked{let off=wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");done(unsafe{RegDeleteKeyValueW(HKEY_CURRENT_USER,off.as_ptr(),name.as_ptr())})?;}
 Ok(())
}
#[cfg(not(windows))] pub fn autostart(_:&Value,_:bool)->Result<()>{Ok(())}

type Change=(Option<(u32,u32)>,mpsc::Sender<bool>);
#[derive(Default)]
pub struct Reader{
 #[cfg_attr(not(windows),allow(dead_code))] keys:Mutex<Option<(u32,mpsc::Sender<Change>)>>,
 /// The key in the settings is registered; false when another application holds it, None until the first try.
 active:Mutex<Option<bool>>,
 /// The text being read, or waiting for the window to pick it up. None when nothing is read.
 text:Mutex<Option<String>>,
 /// The window was asked for by a press and not put away since; changed while `text` is locked.
 asked:AtomicBool,
 /// The window stays when it is closed (`keep`).
 stays:AtomicBool,
 /// Held while the window is made: a press that comes meanwhile waits for that one instead of making a second.
 opening:Mutex<()>,
 /// The last press took nothing because the clipboard could not have been put back.
 kept:AtomicBool,
 /// Counts readings: one that is not the latest stops.
 run:Arc<AtomicU64>,
 /// The same for the trial sentences of the main window.
 trial:Arc<AtomicU64>,
}
impl Reader{
 fn stop(&self){let mut text=self.text.lock().unwrap();self.end(&mut text);self.asked.store(false,Ordering::Relaxed);}
 fn end(&self,text:&mut Option<String>){self.run.fetch_add(1,Ordering::Relaxed);*text=None;}
}

/// Puts the settings into effect: the key, and the tray icon while Vang stays open in the background.
pub fn apply(app:&AppHandle,settings:&Value){
 let reader=app.state::<Reader>();
 #[cfg(windows)] {
  let mut keys=reader.keys.lock().unwrap();if keys.is_none(){*keys=listen(app.clone());}
  let done=keys.as_ref().and_then(|(thread,tx)|{let (reply,answer)=mpsc::channel();tx.send((parse_hotkey(hotkey_of(settings)),reply)).ok()?;
   unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(*thread,windows_sys::Win32::UI::WindowsAndMessaging::WM_APP,0,0);}
   // A press being handled can hold the thread for a moment.
   answer.recv_timeout(std::time::Duration::from_secs(5)).ok()});
  *reader.active.lock().unwrap()=Some(done==Some(true));
 }
 #[cfg(not(windows))] {*reader.active.lock().unwrap()=Some(false);}
 if stays(settings){if app.tray_by_id("vang").is_none(){let _=tray(app);}}else{app.remove_tray_by_id("vang");}
}
fn tray(app:&AppHandle)->tauri::Result<()>{
 use tauri::{menu::{Menu,MenuItem},tray::{MouseButton,MouseButtonState,TrayIconBuilder,TrayIconEvent}};
 let menu=Menu::with_items(app,&[&MenuItem::with_id(app,"open","Mở Vang",true,None::<&str>)?,&MenuItem::with_id(app,"quit","Thoát",true,None::<&str>)?])?;
 let mut icon=TrayIconBuilder::with_id("vang").tooltip("Vang").menu(&menu).show_menu_on_left_click(false)
  .on_tray_icon_event(|icon,e|if let TrayIconEvent::Click{button:MouseButton::Left,button_state:MouseButtonState::Up,..}=e{show_main(icon.app_handle())});
 if let Some(i)=app.default_window_icon(){icon=icon.icon(i.clone());}
 icon.build(app)?;Ok(())
}
/// The menu of the tray icon. Set once for the app: Tauri keeps the handler of every icon that was ever made.
pub fn menu(app:&AppHandle,e:tauri::menu::MenuEvent){show_main(app);if e.id()=="quit"{let _=app.emit_to("main","quit",());}}
/// Vang was opened again before the window of a hidden start was there.
pub static WANTED:AtomicBool=AtomicBool::new(false);
pub fn show_main(app:&AppHandle){if let Some(w)=app.get_webview_window("main"){let _=w.unminimize();let _=w.show();let _=w.set_focus();}else{WANTED.store(true,Ordering::Relaxed);}}

/// The thread that owns the key: Windows sends the press to the thread that registered it. It also takes the selected text, so a slow
/// application never holds up the main window.
#[cfg(windows)] fn listen(app:AppHandle)->Option<(u32,mpsc::Sender<Change>)>{
 use windows_sys::{Win32::{System::Threading::GetCurrentThreadId,UI::{Input::KeyboardAndMouse::{RegisterHotKey,UnregisterHotKey,MOD_NOREPEAT},WindowsAndMessaging::*}}};
 let (tx,rx)=mpsc::channel::<Change>();let (ready,started)=mpsc::channel();
 std::thread::spawn(move||unsafe{
  let _=windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED);
  // The first look at the queue makes it; before that nothing can be posted to this thread.
  let mut m:MSG=std::mem::zeroed();PeekMessageW(&mut m,std::ptr::null_mut(),0,0,PM_NOREMOVE);let _=ready.send(GetCurrentThreadId());
  while GetMessageW(&mut m,std::ptr::null_mut(),0,0)>0{match m.message{
   WM_HOTKEY=>{let reader=app.state::<Reader>();let reading=reader.text.lock().unwrap().is_some();
    // Meanwhile the voice is loaded, where it does not stay in memory.
    if !reading{let app=app.clone();std::thread::spawn(move||{let s=app.state::<AppState>();s.runtime.warm(&s.store);});}
    let taken=crate::selection::selected_text(reading);reader.kept.store(taken.is_err(),Ordering::Relaxed);pressed(&app,taken.unwrap_or(None));}
   WM_APP=>while let Ok((key,reply))=rx.try_recv(){UnregisterHotKey(std::ptr::null_mut(),1);let _=reply.send(key.is_some_and(|(mods,vk)|RegisterHotKey(std::ptr::null_mut(),1,mods|MOD_NOREPEAT,vk)!=0));},
   _=>{DispatchMessageW(&m);}}}
 });
 Some((started.recv().ok()?,tx))
}

/// The key was pressed with this text selected. While Vang reads, the key with nothing new selected stops it.
fn pressed(app:&AppHandle,text:Option<String>){
 let reader=app.state::<Reader>();let window=app.get_webview_window(WINDOW);
 {let mut now=reader.text.lock().unwrap();
  if let (Some(_),Some(reading))=(&window,&*now){if text.as_ref().is_none_or(|t|t==reading){drop(now);put_away(app);return}}
  *now=text;reader.asked.store(true,Ordering::Relaxed);}
 let _=open(app);
}
/// Tells the window to look for a text, or makes it: one that never takes the focus, so the selection and the caret stay where they are, and
/// that shows itself once it is drawn (`read_place`).
fn open(app:&AppHandle)->tauri::Result<()>{
 let reader=app.state::<Reader>();let _one=reader.opening.lock().unwrap();if app.get_webview_window(WINDOW).is_some(){return app.emit_to(WINDOW,"read",())}
 tauri::WebviewWindowBuilder::new(app,WINDOW,tauri::WebviewUrl::App("reader.html".into())).title("Vang đang đọc").inner_size(SIZE.0,SIZE.1)
  .decorations(false).transparent(true).shadow(false).resizable(false).maximizable(false).minimizable(false).always_on_top(true).skip_taskbar(true).focusable(false).focused(false).visible(false)
  .additional_browser_args(&crate::browser_args()).build()?;
 // The main window may have been closed while this one was made: it would keep an app without a window alive.
 if app.get_webview_window("main").is_none(){if let Some(w)=app.get_webview_window(WINDOW){let _=w.destroy();}}Ok(())
}
/// Where the voice stays in memory its window stays too, hidden: making a new one can take longer than the first words.
pub fn keep(app:&AppHandle,stays:bool){
 let reader=app.state::<Reader>();reader.stays.store(stays,Ordering::Relaxed);
 match app.get_webview_window(WINDOW){None if stays=>{let _=open(app);},Some(w) if !stays&&!reader.asked.load(Ordering::Relaxed)=>{let _=w.destroy();},_=>{}}
}
/// Ends the reading and its window. One that never showed itself for this press is not kept: its page may have died.
fn put_away(app:&AppHandle){
 let reader=app.state::<Reader>();let window=app.get_webview_window(WINDOW);
 let stays=reader.stays.load(Ordering::Relaxed)&&window.as_ref().is_some_and(|w|w.is_visible().unwrap_or(false));
 // Under the lock, so the window is not hidden after the next press has shown it. Its button and the end of the text can both close it.
 {let mut text=reader.text.lock().unwrap();if !reader.asked.swap(false,Ordering::Relaxed){return}reader.end(&mut text);if let Some(w)=&window{let _=if stays{w.hide()}else{w.destroy()};}}
 if stays{let _=app.emit_to(WINDOW,"read",());}
}
/// The main window takes the reader with it, or the app would live on without a window; a closed reader stops the voice.
pub fn window_gone(app:&AppHandle,label:&str){
 if label==WINDOW{app.state::<Reader>().stop();}else if let Some(w)=app.get_webview_window(WINDOW){let _=w.destroy();}
}

/// Whether the key in the settings works right now; at the start of the app the answer waits for the first try.
#[tauri::command(async)] pub fn read_active(r:State<Reader>)->bool{
 for _ in 0..100{if let Some(a)=*r.active.lock().unwrap(){return a}std::thread::sleep(std::time::Duration::from_millis(50));}
 false
}
/// The text to read; None when nothing was selected, `CLIPBOARD_KEPT` when the clipboard kept Vang from looking, `NOT_ASKED` while the window waits hidden.
#[tauri::command(async)] pub fn read_take(r:State<Reader>)->Result<Option<String>>{let text=r.text.lock().unwrap().clone();if !r.asked.load(Ordering::Relaxed){return Err("NOT_ASKED".into())}if text.is_none()&&r.kept.load(Ordering::Relaxed){return Err("CLIPBOARD_KEPT".into())}Ok(text)}
/// Reads `texts` one after another: `on_audio` gets one WAV each, in order, an empty one for a text without anything to say. The window of the
/// key gets each text in as many WAVs as it is made in, and an empty one after it.
#[tauri::command] pub async fn read_speak(texts:Vec<String>,voice_id:Option<String>,on_audio:Channel<Response>,window:tauri::WebviewWindow,s:State<'_,AppState>,r:State<'_,Reader>)->Result<()>{
 // A newer reading ends the older one of its own window only: a trial sentence in the main window does not cut off what the key reads.
 let aloud=window.label()==WINDOW;let run=if aloud{&r.run}else{&r.trial}.clone();let mine=run.fetch_add(1,Ordering::Relaxed)+1;let (store,runtime)=(s.store.clone(),s.runtime.clone());
 tauri::async_runtime::spawn_blocking(move||runtime.speak(&store,&texts,voice_id.as_deref(),aloud,&||run.load(Ordering::Relaxed)!=mine,&mut|wav|{let _=on_audio.send(Response::new(wav));})).await.map_err(|e|e.to_string())?
}
/// Sizes the window for `scale` (device pixels per CSS pixel, text size included) and, the first time, shows it above the taskbar of the
/// screen the pointer is on.
#[tauri::command(async)] pub fn read_place(scale:f64,window:tauri::WebviewWindow,r:State<Reader>)->Result<()>{
 if !r.asked.load(Ordering::Relaxed){return Ok(())}
 let scale=scale.clamp(0.5,8.0);
 let place=||{
  window.set_size(PhysicalSize::new((SIZE.0*scale).round() as u32,(SIZE.1*scale).round() as u32))?;
  if window.is_visible()?{return Ok(())}
  // Windows does not always tell where the pointer is; the window shows itself all the same.
  let under=window.cursor_position().ok().and_then(|at|window.monitor_from_point(at.x,at.y).ok().flatten());
  if let Some(m)=under.or(window.primary_monitor()?){let a=m.work_area();
   // Windows sizes the window anew when it comes to a screen with another scale.
   let scale=scale*m.scale_factor()/window.scale_factor()?;let (w,h)=(SIZE.0*scale,SIZE.1*scale);
   window.set_position(PhysicalPosition::new(a.position.x+(a.size.width as f64-w) as i32/2,a.position.y+a.size.height as i32-(h+24.0*scale) as i32))?;}
  // One that was closed in the meantime stays closed.
  let _text=r.text.lock().unwrap();if r.asked.load(Ordering::Relaxed){window.show()}else{Ok(())}
 };
 place().map_err(|e:tauri::Error|e.to_string())
}
/// The voice has said all of `text`: from here on the key reads again, the same text too. A press that came in between has a new text, which stays.
#[tauri::command(async)] pub fn read_done(text:String,r:State<Reader>){let mut now=r.text.lock().unwrap();if now.as_ref()==Some(&text){r.end(&mut now);}}
#[tauri::command(async)] pub fn read_close(open_main:bool,app:AppHandle){put_away(&app);if open_main{show_main(&app);}}

#[cfg(test)] mod tests{
 use super::*;use serde_json::json;
 #[test] fn a_key_never_takes_ordinary_typing_or_copying(){
  assert_eq!(parse_hotkey(DEFAULT_HOTKEY),Some((3,0x47)));assert_eq!(parse_hotkey("Ctrl+Shift+9"),Some((6,0x39)));
  assert_eq!(parse_hotkey("F8"),Some((0,0x77)));assert_eq!(parse_hotkey("Shift+F24"),Some((4,0x87)));
  for bad in ["","D","Ctrl+C","Alt+F4","Ctrl+Alt+F4","F12","F0","F08","F25","Ctrl+Ctrl+D","Win+Alt+D","Ctrl+Alt+","Ctrl+Alt+d","Ctrl+Alt+Đ","ctrl+alt+D","Ctrl+Alt"]{assert_eq!(parse_hotkey(bad),None,"{bad}");}
 }
 #[test] fn the_key_is_on_until_it_is_turned_off(){assert_eq!(hotkey_of(&json!({})),DEFAULT_HOTKEY);assert_eq!(hotkey_of(&json!({"hotkey":""})),"");assert_eq!(hotkey_of(&json!({"hotkey":"F8"})),"F8");
  assert!(stays(&json!({"background":true}))&&!stays(&json!({"background":true,"hotkey":""}))&&!stays(&json!({})));
  assert!(include_str!("../../src/hotkey.ts").contains(&format!("DEFAULT_HOTKEY='{DEFAULT_HOTKEY}'")));}
 #[test] fn windows_starts_the_app_without_a_window(){let args=|v:&[&str]|v.iter().map(|s|s.to_string()).collect::<Vec<_>>();
  assert_eq!(run_line(std::path::Path::new(r"C:\Users\Nguyễn A\Vang\vang.exe")),"\"C:\\Users\\Nguyễn A\\Vang\\vang.exe\" --background");
  assert!(starts_hidden(&args(&["vang.exe","--background"]))&&!starts_hidden(&args(&["vang.exe"]))&&!starts_hidden(&args(&["--background"])));}
 #[test] fn the_entry_of_another_copy_is_left_alone_while_it_exists(){
  let exe=std::env::current_exe().unwrap();let (line,other,gone)=(r#""C:\Vang\vang.exe" --background"#,run_line(&exe),r#""C:\no such folder\vang.exe" --background"#);
  let change=|now:Option<&str>,on,asked|entry_change(now,line,on,asked);
  assert_eq!([change(None,true,false),change(None,false,false)],[Some(true),None]);
  assert_eq!([change(Some(&line.to_uppercase()),true,true),change(Some(&line.to_uppercase()),false,false)],[None,Some(false)]);
  assert_eq!([change(Some(&other),true,false),change(Some(&other),true,true),change(Some(&other),false,true)],[None,Some(true),None]);
  assert_eq!([change(Some(gone),true,false),change(Some(gone),false,false)],[Some(true),Some(false)]);
  assert_eq!(change(Some("vang.exe"),false,false),None);}
}
