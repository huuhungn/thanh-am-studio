//! The update download continues after a lost connection instead of starting over.
use std::{io::{Read,Write},net::TcpListener,sync::{Arc,Mutex}};
use tauri::async_runtime::block_on;
use vang::update::{fetch,fetch_verified,runtime_id};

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
fn a_continued_file_that_does_not_verify_is_downloaded_once_more(){
 let tmp=tempfile::tempdir().unwrap();let part=tmp.path().join("9.0.0.partial");std::fs::write(&part,vec![7u8;5000]).unwrap();
 let verify=|b:&[u8]|if b==body(){Ok(())}else{Err("signature".to_string())};
 let (url,asked)=server(body(),vec![(true,usize::MAX),(true,usize::MAX)]);
 block_on(fetch_verified(&client(),url,&part,|_,_|{},verify)).unwrap();
 assert_eq!(std::fs::read(&part).unwrap(),body());assert_eq!(*asked.lock().unwrap(),["bytes=5000-".to_string(),"".into()]);
 // Bad in one go: dropped, and not asked for again.
 std::fs::remove_file(&part).unwrap();let (url,asked)=server(vec![1;9000],vec![(true,usize::MAX)]);
 assert!(block_on(fetch_verified(&client(),url,&part,|_,_|{},verify)).is_err());assert!(!part.exists());assert_eq!(asked.lock().unwrap().len(),1);
}

#[test]
fn a_stopped_download_keeps_what_it_has(){
 let tmp=tempfile::tempdir().unwrap();let part=tmp.path().join("9.0.0.partial");let listener=TcpListener::bind("127.0.0.1:0").unwrap();
 let url:reqwest::Url=format!("http://{}/Vang.exe",listener.local_addr().unwrap()).parse().unwrap();
 // Sends a third, then nothing more, with the connection open.
 let held=std::thread::spawn(move||{let (mut s,_)=listener.accept().unwrap();let _=s.read(&mut [0u8;2048]);let _=s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 300000\r\n\r\n");let _=s.write_all(&body()[..100_000]);s});
 let to=part.clone();let job=tauri::async_runtime::spawn(async move{fetch(&client(),url,&to,|_,_|{}).await});
 let _open=held.join().unwrap();let began=std::time::Instant::now();
 while std::fs::metadata(&part).map_or(0,|m|m.len())<100_000{assert!(began.elapsed().as_secs()<10);std::thread::sleep(std::time::Duration::from_millis(10));}
 job.abort();assert!(block_on(job).is_err());assert_eq!(std::fs::read(&part).unwrap(),&body()[..100_000]);
}

#[test]
fn the_small_package_is_only_for_a_complete_runtime(){
 let tmp=tempfile::tempdir().unwrap();let (dir,list)=(tmp.path().join("runtime"),"00b5bf29727abad0\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad 3 ffmpeg/a b.txt\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 python/python.exe\n");
 assert_eq!(runtime_id(&dir,true),None,"an install from before 2.3.0 has no list");
 for d in ["python","ffmpeg"]{std::fs::create_dir_all(dir.join(d)).unwrap();}
 std::fs::write(dir.join("python/vang-runtime.txt"),list).unwrap();std::fs::write(dir.join("python/python.exe"),"").unwrap();
 assert_eq!(runtime_id(&dir,true),None,"a file is missing");
 std::fs::write(dir.join("ffmpeg/a b.txt"),"ab").unwrap();assert_eq!(runtime_id(&dir,true),None,"a file is cut short");
 std::fs::write(dir.join("ffmpeg/a b.txt"),"abd").unwrap();assert_eq!(runtime_id(&dir,true),None,"a file is damaged");assert!(runtime_id(&dir,false).is_some(),"which only the deep look sees");
 std::fs::write(dir.join("ffmpeg/a b.txt"),"abc").unwrap();assert_eq!(runtime_id(&dir,true).as_deref(),Some("00b5bf29727abad0"));
}
