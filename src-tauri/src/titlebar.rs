//! The native title bar in the app's own colours, and the ground the window shows until the page paints.
use tauri::window::Color;

/// Window ground in the dark theme before the first paint; keep it equal to the page's own dark ground.
pub const DARK_GROUND:Color=Color(0x12,0x11,0x0e,0xff);

/// Win32 COLORREF: 0x00BBGGRR.
pub fn colorref([r,g,b]:[u8;3])->u32{u32::from_le_bytes([r,g,b,0])}

/// Paints caption and border with `color` and the title with `text`. Windows 11 only: Windows 10 rejects the colours and keeps
/// its own title bar, so every result is ignored.
#[tauri::command]
pub fn set_titlebar(window:tauri::WebviewWindow,dark:bool,color:[u8;3],text:[u8;3]){
 #[cfg(windows)] if let Ok(h)=window.hwnd(){
  use windows_sys::Win32::Graphics::Dwm::*;
  for (attribute,value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE,dark as u32),(DWMWA_CAPTION_COLOR,colorref(color)),(DWMWA_BORDER_COLOR,colorref(color)),(DWMWA_TEXT_COLOR,colorref(text))]{unsafe{DwmSetWindowAttribute(h.0,attribute as u32,(&raw const value).cast(),4);}}
 }
 #[cfg(not(windows))] let _=(window,dark,color,text);
}

/// Windows' app theme. The app's own choice lives in the page's storage, which cannot be read before the page loads.
#[cfg(windows)] pub fn system_dark()->bool{
 use windows_sys::{w,Win32::System::Registry::{RegGetValueW,HKEY_CURRENT_USER,RRF_RT_REG_DWORD}};
 let (mut light,mut size)=(1u32,4u32);
 unsafe{RegGetValueW(HKEY_CURRENT_USER,w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),w!("AppsUseLightTheme"),RRF_RT_REG_DWORD,std::ptr::null_mut(),(&raw mut light).cast(),&mut size)==0&&light==0}
}
#[cfg(not(windows))] pub fn system_dark()->bool{false}
