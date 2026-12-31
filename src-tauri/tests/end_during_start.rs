//! Its own binary: it starts itself again as the program that Windows ends.
#![cfg(windows)]
use std::process::Command;
use windows_sys::{w,Win32::UI::WindowsAndMessaging::*};

/// A window and a message loop without tao's event loop, as during a start. Exit code 7: the message reached the window.
#[test] #[ignore="the child of the test below"]
fn child(){
 let watch=vang::end_with_session();
 if std::env::var_os("VANG_TEST_STARTED").is_some(){watch()}
 let h=unsafe{CreateWindowExW(0,w!("STATIC"),std::ptr::null(),0,0,0,0,0,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null())};
 assert!(!h.is_null());let target=h as usize;
 // From another thread, as the Restart Manager sends it. A cancelled end (0) must change nothing.
 std::thread::spawn(move||unsafe{for ending in [0,1]{SendMessageW(target as _,WM_ENDSESSION,ending,1);}std::process::exit(7)});
 let mut m=MSG::default();while unsafe{GetMessageW(&mut m,std::ptr::null_mut(),0,0)}>0{unsafe{DispatchMessageW(&m);}}
}

#[test]
fn a_session_end_during_the_start_ends_the_program_and_later_reaches_the_window(){
 let run=|started:bool|{let mut c=Command::new(std::env::current_exe().unwrap());c.args(["--exact","child","--ignored","--test-threads=1"]);if started{c.env("VANG_TEST_STARTED","1");}c.output().unwrap().status.code()};
 assert_eq!(run(false),Some(0));
 assert_eq!(run(true),Some(7));
}
