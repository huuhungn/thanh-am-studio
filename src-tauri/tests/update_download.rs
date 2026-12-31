//! The update download continues after a lost connection instead of starting over.
use std::{io::{Read,Write},net::TcpListener,sync::{Arc,Mutex}};
use tauri::async_runtime::block_on;
use vang::update::{fetch,runtime_id};

/// Answers one request per entry of `script`: whether it honours ranges, and after how many body bytes the connection drops.
/// Returns the address and the `range` header of every request.
fn server(body:Vec<u8>,script:Vec<(bool,usize)>)->(reqwest::Url,Arc<Mutex<Vec<String>>>){
 let listener=TcpListener::bind("127.0.0.1:0").unwrap();let url=format!("http://{}/Vang.exe",listener.local_addr().unwrap()).parse().unwrap();
 let asked=Arc::new(Mutex::new(Vec::new()));let log=asked.clone();
 std::thread::spawn(move||for (ranges,cut) in script{
  let (mut socket,_)=listener.accept().unwrap();let mut head=Vec::new();let mut byte=[0u8;1];
  while !head.ends_with(b"\r\n\r\n"){if socket.read(&mut byte).unwrap()==0{break}head.push(byte[0]);}
  let head=String::from_utf8(head).unwrap().to_lowercase();
  let range=head.lines().find_map(|l|l.strip_prefix("range: ")).unwrap_or("").to_string();log.lock().unwrap().push(range.clone());
  let from=range.strip_prefix("bytes=").and_then(|r|r.trim_end_matches('-').parse::<usize>().ok()).filter(|_|ranges).unwrap_or(0);
  if from>=body.len(){let _=socket.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");continue}
  let status=if from>0{"206 Partial Content"}else{"200 OK"};let rest=&body[from..];
  let _=socket.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",rest.len()).as_bytes());
  let _=socket.write_all(&rest[..rest.len().min(cut)]);
 });
 (url,asked)
}
fn client()->reqwest::Client{let _=rustls::crypto::ring::default_provider().install_default();reqwest::Client::new()}
fn body()->Vec<u8>{(0..300_000u32).map(|i|(i%251) as u8).collect()}

#[test]
fn a_lost_connection_is_picked_up_where_it_ended(){
 let tmp=tempfile::tempdir().unwrap();let part=tmp.path().join("9.0.0.partial");
 let (url,asked)=server(body(),vec![(true,120_000),(true,usize::MAX),(true,usize::MAX)]);
 assert!(block_on(fetch(&client(),url.clone(),&part,|_,_|{})).is_err());
 let kept=std::fs::metadata(&part).unwrap().len();assert!(kept>0&&kept<=120_000,"{kept}");
 let mut seen=Vec::new();block_on(fetch(&client(),url.clone(),&part,|done,total|seen.push((done,total)))).unwrap();
 assert_eq!(std::fs::read(&part).unwrap(),body());
 assert_eq!(seen.first(),Some(&(kept,Some(300_000))),"progress starts at what is already there");assert_eq!(seen.last(),Some(&(300_000,Some(300_000))));
 // Complete but not yet checked (the app was closed in between): the server has nothing more, and that is no failure.
 block_on(fetch(&client(),url,&part,|_,_|{})).unwrap();assert_eq!(std::fs::read(&part).unwrap(),body());
 assert_eq!(*asked.lock().unwrap(),["".to_string(),format!("bytes={kept}-"),"bytes=300000-".into()]);
}

#[test]
fn a_server_without_ranges_starts_the_file_over(){
 let tmp=tempfile::tempdir().unwrap();let part=tmp.path().join("9.0.0.partial");std::fs::write(&part,vec![7u8;5000]).unwrap();
 let (url,_)=server(body(),vec![(false,usize::MAX)]);
 block_on(fetch(&client(),url,&part,|_,_|{})).unwrap();assert_eq!(std::fs::read(&part).unwrap(),body());
}

#[test]
fn the_small_package_is_only_for_a_complete_runtime(){
 let tmp=tempfile::tempdir().unwrap();let (dir,list)=(tmp.path().join("runtime"),"00b5bf29727abad0\nab12 3 ffmpeg/a b.txt\ncd34 0 python/python.exe\n");
 assert_eq!(runtime_id(&dir),None,"an install from before 2.3.0 has no list");
 for d in ["python","ffmpeg"]{std::fs::create_dir_all(dir.join(d)).unwrap();}
 std::fs::write(dir.join("python/vang-runtime.txt"),list).unwrap();std::fs::write(dir.join("python/python.exe"),"").unwrap();
 assert_eq!(runtime_id(&dir),None,"a file is missing");
 std::fs::write(dir.join("ffmpeg/a b.txt"),"ab").unwrap();assert_eq!(runtime_id(&dir),None,"a file is cut short");
 std::fs::write(dir.join("ffmpeg/a b.txt"),"abc").unwrap();assert_eq!(runtime_id(&dir).as_deref(),Some("00b5bf29727abad0"));
}
