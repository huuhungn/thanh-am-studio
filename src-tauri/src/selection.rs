//! The text selected in whatever application the user is in. UI Automation first, which touches nothing; an application that does not
//! answer there gets one Ctrl+Insert, with the clipboard put back as it was. The text is never stored or logged.
use std::{thread::sleep,time::{Duration,Instant}};
use windows::Win32::{System::Com::{CoCreateInstance,CLSCTX_INPROC_SERVER},UI::Accessibility::{CUIAutomation8,IUIAutomation2,IUIAutomationTextPattern,UIA_TextPatternId}};
use windows_sys::{w,Win32::{Foundation::{GlobalFree,HWND},System::{DataExchange::*,Memory::*},UI::{Input::KeyboardAndMouse::*,WindowsAndMessaging::{GetClassNameW,GetForegroundWindow}}}};

/// shortcut: the rest of a longer selection is not read (this is about two hours of speech); raise it when someone reads whole books this way.
const MAX_TEXT:usize=100_000;
/// A clipboard bigger than this is left alone, so nothing of it can be lost: the text is then only taken through UI Automation.
const MAX_CLIPBOARD:usize=64_000_000;
const UNICODE_TEXT:u32=13;

/// What is selected, or None. `owner` is a window of this thread, which owns the clipboard while it is put back; COM is initialised here.
pub fn selected_text(owner:HWND)->Option<String>{
 let clean=|t:String|{let t=tidy(&t);(!t.is_empty()).then_some(t)};
 match from_automation(){
  Ok(Focused::Password)=>None,
  Ok(Focused::Text(t))=>clean(t).or_else(||from_clipboard(owner).and_then(clean)),
  Err(_)=>from_clipboard(owner).and_then(clean),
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

/// The clipboard, open until this is dropped.
struct Clipboard;
impl Clipboard{fn open(owner:HWND)->Option<Self>{(0..15).find_map(|i|{if i>0{sleep(Duration::from_millis(15));}(unsafe{OpenClipboard(owner)}!=0).then_some(Clipboard)})}}
impl Drop for Clipboard{fn drop(&mut self){unsafe{CloseClipboard();}}}
type Saved=Vec<(u32,Vec<u8>)>;

/// Formats whose data is not plain memory: GDI handles (Windows makes the bitmap again from the DIB that is kept), owner-drawn and private
/// ones, and OLE's own pointers into the application that copied.
fn plain(format:u32)->bool{
 if matches!(format,2|3|9|14|0x80..=0x8e|0x200..=0x3ff){return false}
 let mut name=[0u16;64];let n=unsafe{GetClipboardFormatNameW(format,name.as_mut_ptr(),64)} as usize;
 !["DataObject","Ole Private Data"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
}
fn bytes(format:u32)->Option<Vec<u8>>{unsafe{
 let h=GetClipboardData(format);if h.is_null(){return None}
 let size=GlobalSize(h);let p=GlobalLock(h) as *const u8;if p.is_null(){return None}
 let data=std::slice::from_raw_parts(p,size).to_vec();GlobalUnlock(h);Some(data)
}}
/// Everything on the clipboard that can be put back; None when it is too big.
fn save(_open:&Clipboard)->Option<Saved>{
 let (mut all,mut size,mut format)=(Vec::new(),0,0);
 loop{format=unsafe{EnumClipboardFormats(format)};if format==0{return Some(all)}
  if !plain(format){continue}
  if let Some(b)=bytes(format){size+=b.len();if size>MAX_CLIPBOARD{return None}all.push((format,b));}}
}
fn put(format:u32,data:&[u8]){unsafe{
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
fn wide_text(data:&[u8])->String{let units:Vec<u16>=data.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).take_while(|&u|u!=0).collect();String::from_utf16_lossy(&units)}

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

fn from_clipboard(owner:HWND)->Option<String>{
 if !modifiers_up(){return None}
 let saved=save(&Clipboard::open(owner)?)?;
 let before=unsafe{GetClipboardSequenceNumber()};let copy=copy_key();
 send(&[key(VK_CONTROL,false),key(copy,false),key(copy,true),key(VK_CONTROL,true)]);
 let end=Instant::now()+Duration::from_millis(700);
 while unsafe{GetClipboardSequenceNumber()}==before{if Instant::now()>end{return None}sleep(Duration::from_millis(10));}
 sleep(Duration::from_millis(30)); // the application may still be adding formats
 let open=Clipboard::open(owner)?;let text=bytes(UNICODE_TEXT).map(|b|wide_text(&b));
 restore(&open,&saved);text
}

#[cfg(test)] mod tests{
 use super::*;
 #[test] fn tidies_what_applications_return(){
  assert_eq!(tidy("  Một\r\nhai\rba\u{b}bốn\u{fffc}\0 "),"Một\nhai\nba\nbốn");
  assert_eq!(tidy(" \r\n\u{fffc} "),"");
  assert_eq!(tidy(&"ă".repeat(MAX_TEXT+5)).chars().count(),MAX_TEXT);
 }
 #[test] fn reads_clipboard_text_up_to_its_nul(){let b:Vec<u8>="Chữ\0rác".encode_utf16().flat_map(u16::to_le_bytes).collect();assert_eq!(wide_text(&b),"Chữ");assert_eq!(wide_text(&[]),"");}
 #[test] fn keeps_only_formats_that_are_plain_memory(){for f in [2,3,9,14,0x80,0x8e,0x200,0x300,0x3ff]{assert!(!plain(f),"{f:#x}");}for f in [1,8,UNICODE_TEXT,15,17]{assert!(plain(f),"{f}");}assert!(!plain(unsafe{RegisterClipboardFormatW(w!("DataObject"))}));assert!(plain(unsafe{RegisterClipboardFormatW(w!("HTML Format"))}));}
 /// On a window station of its own, which has its own clipboard: the one of whoever runs the tests is not touched.
 #[test] fn puts_the_clipboard_back_as_it_was(){
  use windows_sys::Win32::{System::StationsAndDesktops::*,UI::WindowsAndMessaging::{CreateWindowExW,HWND_MESSAGE}};
  unsafe{
   let station=CreateWindowStationW(std::ptr::null(),0,0x37f,std::ptr::null());assert!(!station.is_null());assert_ne!(SetProcessWindowStation(station),0);
   let desktop=CreateDesktopW(w!("vang-test"),std::ptr::null(),std::ptr::null(),0,0x1ff,std::ptr::null());assert!(!desktop.is_null());assert_ne!(SetThreadDesktop(desktop),0);
   let owner=CreateWindowExW(0,w!("STATIC"),std::ptr::null(),0,0,0,0,0,HWND_MESSAGE,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null());assert!(!owner.is_null());
   let html=RegisterClipboardFormatW(w!("HTML Format"));let text:Vec<u8>="Của tôi\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
   let open=Clipboard::open(owner).unwrap();EmptyClipboard();put(html,b"<b>x</b>");put(UNICODE_TEXT,&text);let saved=save(&open).unwrap();
   EmptyClipboard();put(UNICODE_TEXT,&"khác\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());assert_eq!(bytes(UNICODE_TEXT).map(|b|wide_text(&b)).unwrap(),"khác");
   restore(&open,&saved);assert_eq!(bytes(UNICODE_TEXT).map(|b|wide_text(&b)).unwrap(),"Của tôi");assert!(bytes(html).unwrap().starts_with(b"<b>x</b>"));
   assert_ne!(IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))),0);
   restore(&open,&Vec::new());assert_eq!(CountClipboardFormats(),0);
  }
 }
}
