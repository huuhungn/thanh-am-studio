//! The text selected in whatever application the user is in. UI Automation first, which touches nothing; an application that does not
//! answer there gets one Ctrl+Insert, with the clipboard put back as it was. The text is never stored or logged.
use std::{thread::sleep,time::{Duration,Instant}};
use windows::Win32::{System::Com::{CoCreateInstance,CLSCTX_INPROC_SERVER},UI::Accessibility::{CUIAutomation8,IUIAutomation2,IUIAutomationTextPattern,UIA_TextPatternId}};
use windows_sys::{w,Win32::{Foundation::{GlobalFree,HWND},Graphics::Gdi::{DeleteEnhMetaFile,GetEnhMetaFileBits,SetEnhMetaFileBits},System::{DataExchange::*,Memory::*},UI::{Input::KeyboardAndMouse::*,WindowsAndMessaging::{CreateWindowExW,DestroyWindow,GetClassNameW,GetForegroundWindow,HWND_MESSAGE}}}};

/// shortcut: the rest of a longer selection is not read (this is about two hours of speech); raise it when someone reads whole books this way.
const MAX_TEXT:usize=100_000;
/// A clipboard bigger than this is left alone, so nothing of it can be lost: the text is then only taken through UI Automation.
const MAX_CLIPBOARD:usize=256_000_000; // a 4K screenshot is 66 MB: Windows offers it in two forms
/// How long an application may take to give what is on the clipboard: until then no other application can use it.
const MAX_SAVE:Duration=Duration::from_secs(1);
const UNICODE_TEXT:u32=13;
const ENHMETAFILE:u32=14;
const HDROP:u32=15;

/// The clipboard holds something that could not be put back, so the application was not asked to copy.
#[derive(Debug,PartialEq)]
pub struct Kept;
type Taken=Result<Option<String>,Kept>;

/// What is selected, or None. While Vang is `reading`, an application that says nothing is selected is believed: some copy the whole line
/// then, and the key was pressed to stop. COM is initialised on this thread.
pub fn selected_text(reading:bool)->Taken{
 let clean=|t:String|{let t=tidy(&t);(!t.is_empty()).then_some(t)};let copied=||from_clipboard().map(|t|t.and_then(clean));
 match from_automation(){
  Ok(Focused::Password)=>Ok(None),
  Ok(Focused::Text(t))=>match clean(t){None if !reading=>copied(),t=>Ok(t)},
  Err(_)=>copied(),
 }
}
/// Line ends as `\n`, no embedded-object marks or NULs, trimmed, at most `MAX_TEXT` characters.
pub fn tidy(text:&str)->String{text.replace("\r\n","\n").replace(['\r','\u{b}','\u{c}','\u{2028}','\u{2029}'],"\n").replace(['\u{fffc}','\0'],"").trim().chars().take(MAX_TEXT).collect()}

/// A password field is never read, not through the clipboard either.
enum Focused{Password,Text(String)}
fn from_automation()->windows::core::Result<Focused>{unsafe{
 let ui:IUIAutomation2=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER)?;
 // An application that hangs must not hold the key back.
 ui.SetConnectionTimeout(400)?;ui.SetTransactionTimeout(400)?;
 let focused=ui.GetFocusedElement()?;
 if focused.CurrentIsPassword()?.as_bool(){return Ok(Focused::Password)}
 let ranges=focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?.GetSelection()?;
 let mut text=String::new();
 for i in 0..ranges.Length()?{if i>0{text.push('\n');}text+=&ranges.GetElement(i)?.GetText(MAX_TEXT as i32)?.to_string();}
 Ok(Focused::Text(text))
}}

/// The window that owns the clipboard while it is put back. It must not outlive that: whoever empties the clipboard next waits until the
/// owner's thread has answered, and this thread answers nobody while it waits for a copy.
struct Owner(HWND);
impl Owner{fn new()->Option<Self>{let h=unsafe{CreateWindowExW(0,w!("STATIC"),std::ptr::null(),0,0,0,0,0,HWND_MESSAGE,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null())};(!h.is_null()).then_some(Owner(h))}}
impl Drop for Owner{fn drop(&mut self){unsafe{DestroyWindow(self.0);}}}
/// The clipboard, open until this is dropped.
struct Clipboard;
impl Clipboard{fn open(owner:&Owner,tries:u32)->Option<Self>{(0..tries).find_map(|i|{if i>0{sleep(Duration::from_millis(15));}(unsafe{OpenClipboard(owner.0)}!=0).then_some(Clipboard)})}}
impl Drop for Clipboard{fn drop(&mut self){unsafe{CloseClipboard();}}}
type Saved=Vec<(u32,Vec<u8>)>;

#[derive(Debug,PartialEq)]
enum Format{/** Memory, or an enhanced metafile. */Kept,/** Windows makes it again from a kept one (bitmap, palette, old metafile), it only shows another one, or it is OLE's own pointer into the application that copied. */Skipped,/** Owner-drawn, private or handed over piece by piece: it cannot be put back. */Lost}
fn kind(format:u32)->Format{
 if matches!(format,2|3|9|0x81..=0x8e){return Format::Skipped}
 if matches!(format,0x80|0x200..=0x3ff){return Format::Lost}
 let mut name=[0u16;64];let n=unsafe{GetClipboardFormatNameW(format,name.as_mut_ptr(),64)} as usize;
 match String::from_utf16_lossy(&name[..n]).as_str(){"DataObject"|"Ole Private Data"=>Format::Skipped,// Explorer offers the contents of the files it also names; those of a mail attachment are nowhere else.
  "FileContents"=>if unsafe{IsClipboardFormatAvailable(HDROP)}!=0{Format::Skipped}else{Format::Lost},_=>Format::Kept}
}
fn bytes(format:u32)->Option<Vec<u8>>{unsafe{
 let h=GetClipboardData(format);if h.is_null(){return None}
 if format==ENHMETAFILE{let mut data=vec![0;GetEnhMetaFileBits(h,0,std::ptr::null_mut()) as usize];return (GetEnhMetaFileBits(h,data.len() as u32,data.as_mut_ptr())!=0).then_some(data)}
 let size=GlobalSize(h);let p=GlobalLock(h) as *const u8;if p.is_null(){return None}
 let data=std::slice::from_raw_parts(p,size).to_vec();GlobalUnlock(h);Some(data)
}}
/// Everything on the clipboard; None when it is too big, too slow or cannot be put back.
fn save(_open:&Clipboard)->Option<Saved>{
 let (mut all,mut size,mut format,end)=(Vec::new(),0,0,Instant::now()+MAX_SAVE);
 loop{format=unsafe{EnumClipboardFormats(format)};if format==0{return Some(all)}
  match kind(format){Format::Kept=>{},Format::Skipped=>continue,Format::Lost=>return None}
  match bytes(format){Some(b)=>{size+=b.len();all.push((format,b));}
   // OLE offers forms of an object that it cannot always hand over; without a standard one something would be missing.
   None if format<0xc000=>return None,None=>{}}
  if size>MAX_CLIPBOARD||Instant::now()>end{return None}}
}
fn put(format:u32,data:&[u8]){unsafe{
 if format==ENHMETAFILE{let h=SetEnhMetaFileBits(data.len() as u32,data.as_ptr());if !h.is_null()&&SetClipboardData(format,h).is_null(){DeleteEnhMetaFile(h);}return}
 let h=GlobalAlloc(GMEM_MOVEABLE,data.len().max(1));if h.is_null(){return}
 let p=GlobalLock(h) as *mut u8;if p.is_null(){GlobalFree(h);return}
 std::ptr::copy_nonoverlapping(data.as_ptr(),p,data.len());GlobalUnlock(h);
 if SetClipboardData(format,h).is_null(){GlobalFree(h);}
}}
/// Puts `saved` back, marked so that clipboard history and clipboard managers do not list it a second time.
fn restore(_open:&Clipboard,saved:&Saved){
 unsafe{EmptyClipboard();}
 if saved.is_empty(){return}
 for (format,data) in saved{put(*format,data);}
 for name in [w!("ExcludeClipboardContentFromMonitorProcessing"),w!("CanIncludeInClipboardHistory"),w!("CanUploadToCloudClipboard")]{put(unsafe{RegisterClipboardFormatW(name)},&[0;4]);}
}
fn wide_text(data:&[u8])->String{let units:Vec<u16>=data.as_chunks().0.iter().map(|c|u16::from_le_bytes(*c)).take_while(|&u|u!=0).collect();String::from_utf16_lossy(&units)}

fn key(vk:u16,up:bool)->INPUT{
 let flags=if up{KEYEVENTF_KEYUP}else{0}|if vk==VK_INSERT{KEYEVENTF_EXTENDEDKEY}else{0};
 INPUT{r#type:INPUT_KEYBOARD,Anonymous:INPUT_0{ki:KEYBDINPUT{wVk:vk,wScan:0,dwFlags:flags,time:0,dwExtraInfo:0}}}
}
fn send(keys:&[INPUT]){unsafe{SendInput(keys.len() as u32,keys.as_ptr(),std::mem::size_of::<INPUT>() as i32);}}
/// Waits for the hotkey's own modifiers to come up: held, they would turn the copy into another shortcut. False when they stay down.
fn modifiers_up()->bool{
 let end=Instant::now()+Duration::from_millis(1500);
 loop{
  if [VK_CONTROL,VK_MENU,VK_SHIFT,VK_LWIN,VK_RWIN].iter().all(|&k|unsafe{GetAsyncKeyState(k as i32)}>=0){return true}
  if Instant::now()>end{return false}
  sleep(Duration::from_millis(10));
 }
}
/// Ctrl+Insert copies almost everywhere and, unlike Ctrl+C, never stops a program in a terminal. Acrobat only knows Ctrl+C.
fn copy_key()->u16{let mut class=[0u16;32];let n=unsafe{GetClassNameW(GetForegroundWindow(),class.as_mut_ptr(),32)} as usize;if String::from_utf16_lossy(&class[..n]).starts_with("Acrobat"){VK_C}else{VK_INSERT}}

/// Editors that copy the whole line when nothing is selected say so: Visual Studio and Scintilla (Notepad++) with a format, VS Code inside
/// the one Chromium keeps a page's own formats in.
fn whole_line()->bool{unsafe{
 let vscode:Vec<u8>="\"isFromEmptySelection\":true".encode_utf16().flat_map(u16::to_le_bytes).collect();
 IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("MSDEVLineSelect")))!=0||bytes(RegisterClipboardFormatW(w!("Chromium Web Custom MIME Data Format"))).is_some_and(|b|b.windows(vscode.len()).any(|x|x==vscode))
}}
fn from_clipboard()->Taken{
 if !modifiers_up(){return Ok(None)}
 let copy=copy_key();take(||send(&[key(VK_CONTROL,false),key(copy,false),key(copy,true),key(VK_CONTROL,true)]))
}
/// The text `copy` makes the application put on the clipboard, which is then put back.
/// shortcut: a copy that comes later than a second stays on the clipboard, as if the user had copied it. Putting the old one back then could
/// just as well undo a copy the user made in the meantime; the two look the same.
fn take(copy:impl FnOnce())->Taken{
 let Some(owner)=Owner::new() else{return Ok(None)};let saved=save(&Clipboard::open(&owner,15).ok_or(Kept)?).ok_or(Kept)?;
 let before=unsafe{GetClipboardSequenceNumber()};copy();
 let end=Instant::now()+Duration::from_secs(1);
 while unsafe{GetClipboardSequenceNumber()}==before{if Instant::now()>end{return Ok(None)}sleep(Duration::from_millis(10));}
 sleep(Duration::from_millis(30)); // the application may still be adding formats
 // From here on something of the user's is missing: a clipboard manager may hold it for a while, so try for three seconds.
 let Some(open)=Clipboard::open(&owner,200) else{return Ok(None)};let text=if whole_line(){None}else{bytes(UNICODE_TEXT).map(|b|wide_text(&b))};
 restore(&open,&saved);Ok(text)
}

#[cfg(test)] mod tests{
 use super::*;
 #[test] fn tidies_what_applications_return(){
  assert_eq!(tidy("  Một\r\nhai\rba\u{b}bốn\u{fffc}\0 "),"Một\nhai\nba\nbốn");
  assert_eq!(tidy(" \r\n\u{fffc} "),"");
  assert_eq!(tidy(&"ă".repeat(MAX_TEXT+5)).chars().count(),MAX_TEXT);
 }
 #[test] fn reads_clipboard_text_up_to_its_nul(){let b:Vec<u8>="Chữ\0rác".encode_utf16().flat_map(u16::to_le_bytes).collect();assert_eq!(wide_text(&b),"Chữ");assert_eq!(wide_text(&[]),"");}
 #[test] fn knows_which_formats_can_be_put_back(){
  let named=|name|kind(unsafe{RegisterClipboardFormatW(name)});
  for f in [1,8,UNICODE_TEXT,ENHMETAFILE,15,17]{assert_eq!(kind(f),Format::Kept,"{f}");}for f in [2,3,9,0x81,0x8e]{assert_eq!(kind(f),Format::Skipped,"{f}");}for f in [0x80,0x200,0x300,0x3ff]{assert_eq!(kind(f),Format::Lost,"{f:#x}");}
  assert_eq!(named(w!("DataObject")),Format::Skipped);assert_eq!(named(w!("HTML Format")),Format::Kept);
 }
 /// On a window station of its own, which has its own clipboard: the one of whoever runs the tests is not touched.
 #[test] fn puts_the_clipboard_back_as_it_was(){
  use windows_sys::Win32::{Graphics::Gdi::{CloseEnhMetaFile,CreateEnhMetaFileW},System::StationsAndDesktops::*};
  unsafe{
   let station=CreateWindowStationW(std::ptr::null(),0,0x37f,std::ptr::null());assert!(!station.is_null());assert_ne!(SetProcessWindowStation(station),0);
   let desktop=CreateDesktopW(w!("vang-test"),std::ptr::null(),std::ptr::null(),0,0x1ff,std::ptr::null());assert!(!desktop.is_null());assert_ne!(SetThreadDesktop(desktop),0);
   let owner=Owner::new().unwrap();let utf16=|t:&str|t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
   let html=RegisterClipboardFormatW(w!("HTML Format"));let text=utf16("Của tôi");
   let open=Clipboard::open(&owner,15).unwrap();EmptyClipboard();put(html,b"<b>x</b>");put(UNICODE_TEXT,&text);let saved=save(&open).unwrap();
   EmptyClipboard();put(UNICODE_TEXT,&utf16("khác"));assert_eq!(bytes(UNICODE_TEXT).map(|b|wide_text(&b)).unwrap(),"khác");
   restore(&open,&saved);assert_eq!(bytes(UNICODE_TEXT).map(|b|wide_text(&b)).unwrap(),"Của tôi");assert!(bytes(html).unwrap().starts_with(b"<b>x</b>"));
   assert_ne!(IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))),0);
   restore(&open,&Vec::new());assert_eq!(CountClipboardFormats(),0);
   // A drawing survives, and what cannot be put back keeps the clipboard from being touched.
   SetClipboardData(ENHMETAFILE,CloseEnhMetaFile(CreateEnhMetaFileW(std::ptr::null_mut(),std::ptr::null(),std::ptr::null(),std::ptr::null())));
   let drawing=save(&open).unwrap();assert_eq!(drawing.len(),1);restore(&open,&drawing);assert_eq!(save(&open).unwrap()[0],drawing[0]);
   EmptyClipboard();put(RegisterClipboardFormatW(w!("FileContents")),b"x");assert!(save(&open).is_none());put(HDROP,b"x");assert_eq!(save(&open).unwrap().len(),1);restore(&open,&saved);drop(open);drop(owner);
   // An application, on a thread of its own, that copies when asked; it waits for the clipboard's last owner to answer, as every one does.
   let desktop=desktop as usize;let (ask,asked)=std::sync::mpsc::channel::<Vec<(u32,Vec<u8>)>>();
   let app=std::thread::spawn(move||{assert_ne!(SetThreadDesktop(desktop as _),0);for all in asked{let me=Owner::new().unwrap();let _open=Clipboard::open(&me,15).unwrap();EmptyClipboard();for (f,d) in &all{put(*f,d);}}});
   let mine=||{let o=Owner::new().unwrap();let _open=Clipboard::open(&o,15).unwrap();(bytes(UNICODE_TEXT).map(|b|wide_text(&b)),bytes(html).is_some_and(|b|b.starts_with(b"<b>x</b>")))};
   // Again and again: Vang put the clipboard back last, so it is the owner the application has to wait for.
   for i in 0..3{assert_eq!(take(||ask.send(vec![(UNICODE_TEXT,utf16("đang chọn"))]).unwrap()),Ok(Some("đang chọn".into())),"{i}");assert_eq!(mine(),(Some("Của tôi".into()),true),"{i}");}
   // A line an editor copied because nothing was selected is not read.
   for (f,d) in [(w!("MSDEVLineSelect"),b"x".to_vec()),(w!("Chromium Web Custom MIME Data Format"),utf16(r#"{"version":1,"isFromEmptySelection":true}"#))]{assert_eq!(take(||ask.send(vec![(UNICODE_TEXT,utf16("cả dòng")),(RegisterClipboardFormatW(f),d)]).unwrap()),Ok(None));assert_eq!(mine(),(Some("Của tôi".into()),true));}
   assert_eq!(take(||{}),Ok(None));assert_eq!(mine(),(Some("Của tôi".into()),true));
   {let o=Owner::new().unwrap();let _open=Clipboard::open(&o,15).unwrap();put(0x200,b"x");}assert_eq!(take(||panic!("asked to copy")),Err(Kept));
   drop(ask);app.join().unwrap();
  }
 }
}
