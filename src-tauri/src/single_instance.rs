//! A second launch checks the running instance before tauri-plugin-single-instance forwards to it.
//! The plugin (2.5.5, windows.rs) finds the first instance by its mutex `{id}-sim` and its hidden window `{id}-sic`/`{id}-siw`,
//! then waits up to 10 s in `SendMessageTimeoutW(SMTO_NORMAL)` and exits silently, also when the window never appears (1 s).
//! This probe uses the same names, so a hung or half-gone first instance gets a message box instead of nothing.
use windows_sys::Win32::{
 Foundation::{CloseHandle,HWND},
 System::RestartManager::*,
 System::Threading::{OpenMutexW,OpenProcess,QueryFullProcessImageNameW,TerminateProcess,PROCESS_QUERY_LIMITED_INFORMATION,PROCESS_TERMINATE,SYNCHRONIZATION_SYNCHRONIZE},
 UI::WindowsAndMessaging::{FindWindowW,SendMessageTimeoutW,SMTO_ABORTIFHUNG,WM_NULL},
};

#[derive(Debug,PartialEq,Eq)]
pub enum Running {
 /// No mutex: this is the first instance.
 No,
 /// The window took the message in time: the plugin forwards the launch as before.
 Answering,
 /// The mutex is held but the window is gone or did not answer in time.
 Unresponsive,
}

const MESSAGE:&str="Vang đang chạy nhưng không phản hồi. Hãy đợi một chút rồi mở lại, hoặc đóng nó trong Task Manager.";

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}

/// The first instance publishes its mutex before it creates the window, so the window gets the plugin's 40 x 25 ms to appear.
pub fn probe(id:&str,timeout_ms:u32)->Running{unsafe{
 let mutex=OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE,0,wide(&format!("{id}-sim")).as_ptr());
 if mutex.is_null(){return Running::No}
 CloseHandle(mutex);
 let (class,name)=(wide(&format!("{id}-sic")),wide(&format!("{id}-siw")));
 let mut hwnd:HWND=std::ptr::null_mut();
 for _ in 0..40{hwnd=FindWindowW(class.as_ptr(),name.as_ptr());if !hwnd.is_null(){break}std::thread::sleep(std::time::Duration::from_millis(25));}
 if hwnd.is_null(){return Running::Unresponsive}
 // ABORTIFHUNG returns at once for a thread that has not pumped messages for about 5 s.
 if SendMessageTimeoutW(hwnd,WM_NULL,0,0,SMTO_ABORTIFHUNG,timeout_ms,std::ptr::null_mut())==0{Running::Unresponsive}else{Running::Answering}
}}

/// Before the plugin's init: shows the box and exits when the running instance does not answer. The wait is the plugin's own 10 s, so a first
/// instance that is only starting (cold start about 4 s, setup runs on its UI thread) still gets the plugin's forward; ABORTIFHUNG ends a real hang at once.
/// shortcut: a first instance whose startup blocks its UI thread for more than about 5 s (ending an old WebView2 below can take most of that) counts as hung to Windows and gets the box.
pub fn exit_if_unresponsive(id:&str){if probe(id,10_000)==Running::Unresponsive{crate::message_box(MESSAGE);std::process::exit(0)}}

/// Processes that have `file` open, asked from Restart Manager.
fn holders(file:&std::path::Path)->Vec<u32>{unsafe{
 let (mut session,mut key)=(0,[0u16;CCH_RM_SESSION_KEY as usize+1]);
 if RmStartSession(&mut session,0,key.as_mut_ptr())!=0{return vec![]}
 let path=wide(&file.to_string_lossy());let mut list:[RM_PROCESS_INFO;8]=std::mem::zeroed();let (mut need,mut n,mut why)=(0,list.len() as u32,0);
 if RmRegisterResources(session,1,&path.as_ptr(),0,std::ptr::null(),0,std::ptr::null())!=0||RmGetList(session,&mut need,&mut n,list.as_mut_ptr(),&mut why)!=0{n=0}
 RmEndSession(session);list[..n as usize].iter().map(|p|p.Process.dwProcessId).collect()
}}

fn end_webview(pid:u32){unsafe{
 let p=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|PROCESS_TERMINATE,0,pid);if p.is_null(){return}
 let mut name=[0u16;1024];let mut n=name.len() as u32;
 if QueryFullProcessImageNameW(p,0,name.as_mut_ptr(),&mut n)!=0&&String::from_utf16_lossy(&name[..n as usize]).to_lowercase().ends_with("\\msedgewebview2.exe"){TerminateProcess(p,1);}
 CloseHandle(p);
}}

/// Ends the WebView2 that a killed app left behind: it can run on for a minute, and no window opens while it has the data folder (0x800700AA).
/// Call it once this is the only instance, so what still holds the folder's lock file belongs to nobody. It gets 2 s to end by itself, as after a normal exit.
/// Chromium deletes the lock file when it ends, so a normal start costs one look for a file.
pub fn end_orphaned_webview(folder:&std::path::Path){
 let lock=folder.join("lockfile");
 for i in 0..20{
  if !lock.exists(){return}
  let pids=holders(&lock);if pids.is_empty(){return}
  if i>=8{pids.into_iter().for_each(end_webview)}
  std::thread::sleep(std::time::Duration::from_millis(250));
 }
}
