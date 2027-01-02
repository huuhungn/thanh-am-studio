//! In-app updates: check the signed release manifest, download the installer in the background, install on request.
//! The updater plugin verifies every package against the public key in tauri.conf.json before running it. Workers
//! sit in a kill-on-close job object, so they end with the app when the installer starts; the kept reader, nearly always there, goes first.
use serde_json::{json,Value};
use std::{io::Write,path::{Path,PathBuf},sync::Mutex,time::Duration};
use tauri::{async_runtime::{spawn,JoinHandle},AppHandle,Emitter,Manager,State};
use tauri_plugin_updater::{Update,UpdaterBuilder,UpdaterExt};
use sha2::{Digest,Sha256};
use crate::store::Result;

#[derive(Default)]
pub struct Updates {found:Mutex<Option<Update>>,ready:Mutex<Option<(Update,PathBuf)>>,stop:Mutex<Option<Stop>>}
type Stop=Box<dyn Fn()+Send>;

/// A stalled connection fails instead of keeping the check or download pending all session; no total timeout, the installer is ~200 MB.
fn patient(c:reqwest::ClientBuilder)->reqwest::ClientBuilder{c.connect_timeout(Duration::from_secs(30)).read_timeout(Duration::from_secs(60))}
fn builder(app:&AppHandle)->UpdaterBuilder{app.updater_builder().configure_client(patient)}
fn client()->Result<reqwest::Client>{
 // The plugin installs its TLS provider in check(), which the acceptance manifest (restore_update) skips.
 let _=rustls::crypto::ring::default_provider().install_default();
 patient(reqwest::Client::builder().user_agent("Vang")).build().map_err(|e|e.to_string())
}
/// Downloaded installers wait here, not in memory, until the app closes; `installing` marks an install in progress and `full` one
/// that did not finish: until an install does, the full installer is taken, which also repairs the runtime.
fn dir(app:&AppHandle)->Result<PathBuf>{Ok(app.path().app_local_data_dir().map_err(|e|e.to_string())?.join("updates"))}
fn runtime_dir(app:&AppHandle)->Result<PathBuf>{Ok(app.path().resource_dir().map_err(|e|e.to_string())?.join("runtime"))}
fn summary(u:&Update)->Value{json!({"version":u.version,"notes":u.body,"date":u.date.map(|d|d.unix_timestamp())})}

/// Looks for a newer release. VANG_UPDATE_MANIFEST (the packaged acceptance harness) reads a local manifest instead of
/// the release feed and also offers the installed version, so a test can reinstall the same signed build; the signature
/// must still match and name that version. Left set by mistake, it only makes the app offer that same build again.
#[tauri::command]
pub async fn update_check(app:AppHandle,u:State<'_,Updates>)->Result<Value>{
 let mut found=match std::env::var("VANG_UPDATE_MANIFEST"){
  Ok(path)=>{let raw:Value=serde_json::from_str(&std::fs::read_to_string(path).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
   builder(&app).version_comparator(|current,release|release.version>=current).build().map_err(|e|e.to_string())?.restore_update(raw).map_err(|e|e.to_string())?}
  Err(_)=>builder(&app).build().map_err(|e|e.to_string())?.check().await.map_err(|e|e.to_string())?,
 };
 if let (Some(update),false)=(&mut found,dir(&app)?.join("full").exists()){
  let runtime=runtime_dir(&app)?;
  if let Some(id)=tauri::async_runtime::spawn_blocking(move||runtime_id(&runtime,false)).await.ok().flatten(){
   let small=&update.raw_json["platforms"][format!("windows-x86_64-runtime-{id}")];
   if let (Some(url),Some(signature))=(small["url"].as_str().and_then(|u|u.parse().ok()),small["signature"].as_str()){(update.download_url,update.signature)=(url,signature.into());}
  }
 }
 // Nothing newer: the installer kept for an earlier update (or the one just installed) is no longer needed.
 // That includes a release withdrawn while its installer waited here.
 if found.is_none(){*u.ready.lock().map_err(|e|e.to_string())?=None;let _=std::fs::remove_dir_all(dir(&app)?);}
 let mut out=found.as_ref().map(summary).unwrap_or(Value::Null);
 // On a connection billed by volume the window asks before the download, and says how large it is.
 if let (Some(update),true)=(&found,metered()){
  let head=client()?.head(update.download_url.clone()).send().await.ok().filter(|r|r.status().is_success());
  out["metered"]=json!(true);out["size"]=json!(head.and_then(|r|r.headers().get("content-length")?.to_str().ok()?.parse::<u64>().ok()));
 }
 *u.found.lock().map_err(|e|e.to_string())?=found;Ok(out)
}

/// The id of the installed Python and FFmpeg, when every file of their list (scripts/small-update.mjs) is there with its size, and
/// with `deep` its content: reading 840 MB takes up to a minute on a cold disk, so only an update about to be kept is worth that.
/// A release that ships the same ones offers a package without them, a tenth of the full installer.
pub fn runtime_id(runtime:&Path,deep:bool)->Option<String>{
 let list=std::fs::read_to_string(runtime.join("python/vang-runtime.txt")).ok()?;let (id,files)=list.split_once('\n')?;
 files.lines().all(|l|{let mut f=l.splitn(3,' ');let (Some(sha),Some(size),Some(path))=(f.next(),f.next(),f.next()) else {return false};let path=runtime.join(path);
  std::fs::metadata(&path).is_ok_and(|m|m.len().to_string()==size)&&(!deep||{let mut h=Sha256::new();std::fs::File::open(&path).is_ok_and(|mut f|std::io::copy(&mut f,&mut h).is_ok())&&format!("{:x}",h.finalize())==sha})}).then(||id.to_string())
}

/// Whether Windows says this connection is billed by volume: mobile data, a phone hotspot, or a network the user marked as
/// metered. Unknown counts as not metered.
fn metered()->bool{
 use windows::Networking::Connectivity::{NetworkCostType,NetworkInformation};
 let cost=||NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType();
 cost().is_ok_and(|c|c==NetworkCostType::Fixed||c==NetworkCostType::Variable)
}

/// Downloads `url` into `part`, continuing after the bytes already there when the server allows it. `progress` gets the bytes
/// on disk and the full size. The caller verifies the result: nothing here proves that old and new bytes belong together.
pub async fn fetch(client:&reqwest::Client,url:reqwest::Url,part:&Path,mut progress:impl FnMut(u64,Option<u64>))->Result<()>{
 let have=std::fs::metadata(part).map_or(0,|m|m.len());
 let mut request=client.get(url).header("accept","application/octet-stream");
 if have>0{request=request.header("range",format!("bytes={have}-"));}
 let mut response=request.send().await.map_err(|e|e.to_string())?;
 // Nothing after the last byte: the file was complete, only its check was still to come.
 if have>0&&response.status()==reqwest::StatusCode::RANGE_NOT_SATISFIABLE{return Ok(())}
 if !response.status().is_success(){return Err(format!("Download request failed with status: {}",response.status()))}
 let resumed=response.status()==reqwest::StatusCode::PARTIAL_CONTENT;
 let mut done=if resumed{have}else{0};let total=response.content_length().map(|n|n+done);
 let mut file=std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(part).map_err(|e|e.to_string())?;
 progress(done,total);
 // No package comes near this; a server gone wrong must not fill the disk before the signature is looked at.
 const MOST:u64=1<<30;
 while let Some(chunk)=response.chunk().await.map_err(|e|e.to_string())?{
  done+=chunk.len() as u64;if done>MOST{return Err("the package is too large".into())}
  file.write_all(&chunk).map_err(|e|e.to_string())?;progress(done,total);
 }
 file.sync_all().map_err(|e|e.to_string())
}

/// `fetch`, then `verify`. Bytes of an earlier try can be the bad ones, so only a download made in one go settles it: a bad file
/// that was continued is dropped and downloaded once more.
pub async fn fetch_verified(client:&reqwest::Client,url:reqwest::Url,part:&Path,mut progress:impl FnMut(u64,Option<u64>),verify:impl Fn(&[u8])->Result<()>)->Result<()>{
 loop{
  let resumed=part.exists();fetch(client,url.clone(),part,&mut progress).await?;
  let Err(e)=verify(&std::fs::read(part).map_err(|e|e.to_string())?) else {return Ok(())};
  std::fs::remove_file(part).map_err(|e|e.to_string())?;if !resumed{return Err(e)}
 }
}

/// Downloads (and verifies) the update found by `update_check` to disk, reporting `update-progress` once per percent; an
/// installer kept from an earlier session is reused when it still matches this update's signature, and a download that was
/// cut off or stopped continues where it ended.
#[tauri::command]
pub async fn update_download(app:AppHandle,u:State<'_,Updates>)->Result<Value>{
 let update=u.found.lock().map_err(|e|e.to_string())?.clone().ok_or("NO_UPDATE")?;
 let dir=dir(&app)?;let small=if update.download_url.path().ends_with("-update.exe"){"-update"}else{""};let file=dir.join(format!("{}{small}.exe",update.version));
 let job=spawn({let (update,dir,file,runtime)=(update.clone(),dir.clone(),file.clone(),runtime_dir(&app)?);async move{
  if std::fs::read(&file).is_ok_and(|b|update.verify(&b).is_ok()){return Ok(())}
  std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
  let (part,mut shown)=(file.with_extension("partial"),None);
  let progress=|done:u64,total:Option<u64>|{let pct=total.map(|t|done*100/t.max(1));if shown!=Some(pct){shown=Some(pct);let _=app.emit("update-progress",json!({"downloaded":done,"total":total}));}};
  fetch_verified(&client()?,update.download_url.clone(),&part,progress,|b|update.verify(b).map_err(|e|e.to_string())).await?;
  // The small package keeps the installed Python and FFmpeg: should one of their files be damaged, the full installer replaces them.
  if !small.is_empty()&&tauri::async_runtime::spawn_blocking(move||runtime_id(&runtime,true)).await.ok().flatten().is_none(){
   std::fs::write(dir.join("full"),"").map_err(|e|e.to_string())?;let _=std::fs::remove_file(&part);return Err("RUNTIME_DAMAGED".into())
  }
  std::fs::rename(&part,&file).map_err(|e|e.to_string())
 }});
 let JoinHandle::Tokio(task)=&job;let handle=task.abort_handle();
 // A page that was loaded again has forgotten its download; two must not write one file.
 if let Some(old)=u.stop.lock().map_err(|e|e.to_string())?.replace(Box::new(move||handle.abort())){old();}
 match job.await{Ok(done)=>done?,Err(tauri::Error::JoinError(e)) if e.is_cancelled()=>return Err("UPDATE_STOPPED".into()),Err(e)=>return Err(e.to_string())}
 let out=summary(&update);*u.ready.lock().map_err(|e|e.to_string())?=Some((update,file.clone()));
 // An older installer stays until this one is ready: the user may close the app during the download.
 for old in std::fs::read_dir(&dir).into_iter().flatten().flatten(){if old.path()!=file&&old.file_name()!="full"{let _=std::fs::remove_file(old.path());}}
 Ok(out)
}

/// Stops the running download; what is on disk stays for the next one.
#[tauri::command]
pub fn update_stop(u:State<'_,Updates>)->Result<()>{if let Some(stop)=u.stop.lock().map_err(|e|e.to_string())?.take(){stop();}Ok(())}

/// Runs the downloaded installer (passive, keeps app data) and exits; `restart` reopens the app afterwards. On failure
/// nothing is lost: the app keeps running and the installer stays ready for another try.
#[tauri::command]
pub async fn update_install(app:AppHandle,restart:bool,u:State<'_,Updates>)->Result<()>{
 let (update,file)=u.ready.lock().map_err(|e|e.to_string())?.clone().ok_or("NO_UPDATE")?;
 // A kept installer that is gone (quarantined, cleaned up) is forgotten, so the next check downloads it again.
 let bytes=std::fs::read(&file).map_err(|e|{if let Ok(mut r)=u.ready.lock(){if r.as_ref().is_some_and(|(_,f)|*f==file){*r=None;}}e.to_string()})?;
 let marker=dir(&app)?.join("installing");std::fs::write(&marker,&update.version).map_err(|e|e.to_string())?;
 app.state::<crate::AppState>().runtime.let_go();
 update.restart_after_install(restart).install(bytes).map_err(|e|{let _=std::fs::remove_file(&marker);e.to_string()})
}

/// The updater copies the installer to `%TEMP%\<app>-<version>-updater-<random>\` and exits without removing it.
/// Removes those copies of this app and returns how many are left (the one a still running installer holds stays).
pub fn remove_installer_copies(temp:&Path,app:&str)->usize{
 let prefix=format!("{app}-");
 std::fs::read_dir(temp).map(|d|d.flatten().filter(|e|{let n=e.file_name().to_string_lossy().into_owned();n.starts_with(&prefix)&&n.contains("-updater-")&&e.file_type().is_ok_and(|t|t.is_dir())}).filter(|e|std::fs::remove_dir_all(e.path()).is_err()).count()).unwrap_or(0)
}
/// The product names before 2.0.0: 1.0.26 to 1.0.32, then up to 1.0.25 (precomposed U+00C2, as tauri.conf.json had it). The
/// updater of those versions names its installer copy after it, so the copy that installed this version carries that name.
pub const LEGACY_NAMES:[&str;2]=["Thanh Am Studio","Thanh \u{c2}m Studio"];

/// A download that was given up a month ago is not worth its 200 MB.
fn forget_old_parts(dir:&Path){for e in std::fs::read_dir(dir).into_iter().flatten().flatten(){let old=e.metadata().and_then(|m|m.modified()).is_ok_and(|t|t.elapsed().is_ok_and(|d|d>Duration::from_secs(30*86400)));if old&&e.path().extension().is_some_and(|x|x=="partial"){let _=std::fs::remove_file(e.path());}}}

/// The version the last install was meant to bring, once: the installer runs after the app exits, so only the next start can tell.
/// When that install took, its kept installer goes too. Installer copies left in the temp folder are removed on every start,
/// retried for a minute because the installer that reopened the app may still be running from one.
#[tauri::command]
pub fn update_last_install(app:AppHandle)->Result<Option<String>>{let (temp,name)=(std::env::temp_dir(),app.package_info().name.clone());std::thread::spawn(move||{for _ in 0..30{if [name.as_str()].iter().chain(&LEGACY_NAMES).map(|n|remove_installer_copies(&temp,n)).sum::<usize>()==0{break}std::thread::sleep(Duration::from_secs(2));}});let dir=dir(&app)?;forget_old_parts(&dir);let v=std::fs::read_to_string(dir.join("installing")).ok();let _=std::fs::remove_file(dir.join("installing"));if v.as_deref()==Some(app.package_info().version.to_string().as_str()){let _=std::fs::remove_dir_all(&dir);}else if v.is_some(){let _=std::fs::write(dir.join("full"),"");}Ok(v)}
