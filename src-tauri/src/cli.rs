//! `vang-cli`: the app's voice and transcription for scripts and agents, without a window, a port or (but for `models install`) the network.
//! It runs the app's own jobs on a store of its own in a temporary folder, uses the installed models where they are, and only ever reads the
//! app's database, so the app may be open or closed and any number of these may run at once. `mcp` is the same behind a stdio MCP server.
use crate::{cover,docx,mcp,models,pack,pdf,read_text,runtime::{total_memory_mb,Runtime,MODELS},save_over,script::{self,Chunk},store::{Result,Store},with_presets,Document};
use rusqlite::{config::DbConfig,Connection,OpenFlags,OptionalExtension};
use serde_json::{json,Value};
use std::{cell::Cell,collections::HashMap,fs::{self,File},io::{Read,Write},path::{Path,PathBuf},sync::{atomic::{AtomicBool,Ordering},mpsc},time::Duration};

const HELP:&str="\
Vang on the command line: Vietnamese text to speech and speech to text, offline.

  vang-cli speak TEXT -o OUT         read a text into OUT (.wav .mp3 .m4a .m4b .flac .opus .mp4)
  vang-cli speak --file F -o OUT     read a .txt, .docx, .epub or .pdf file; an .m4b keeps its chapters
  vang-cli speak - -o OUT            read the UTF-8 text on standard input
      --voice ID                     a voice from `vang-cli voices`; the app's default otherwise
      --speed N                      0.5 to 2, 1 otherwise
      --quick                        read every sentence once; otherwise it is read again until it sounds right, which takes many times as long
      --author A, --cover F          of an .m4b: who wrote it, and its picture (.jpg or .png); those of an .epub otherwise
      --shape S                      of an .mp4, a video of the words, each lit as it is read: 9:16 (default), 16:9 or 1:1
  vang-cli transcribe AUDIO -o OUT   write what is said in a recording or video to OUT (.txt .srt .vtt)
      --speakers                     tell the speakers apart
  vang-cli voices                    list the voices, your own from the app included
  vang-cli models                    list the models and which are installed
  vang-cli models install ID --accept-license
                                     download a model into the app's model folder (the only use of the network)
  vang-cli status                    say what is ready to use
  vang-cli mcp                       serve these as MCP tools on standard input and output

  --force     replace OUT when it exists
  --json      print the result, or {\"error\":{\"code\",\"message\"}}, as JSON on standard output
  --          end of the options, before a TEXT that starts with a dash

Progress and errors go to standard error. Exit codes: 0 done, 1 the job failed, 2 wrong usage, 3 OUT exists,
4 a model or a part of the app is missing, 5 the input is missing or cannot be used, 130 interrupted.
";
pub const AUDIO:&[&str]=&["wav","mp3","m4a","m4b","flac","opus","mp4"];
pub const SHAPES:&[&str]=&["9:16","16:9","1:1"];
pub const TEXT:&[&str]=&["txt","srt","vtt"];

/// The exit code for an error, which starts with its code as everywhere in the app.
fn exit_code(e:&str)->i32{match code(e){
 "USAGE"|"INVALID_MODEL"|"LICENSE_NOT_ACCEPTED"|"VOICE_NOT_FOUND"=>2,
 "OUTPUT_EXISTS"=>3,
 "MODEL_MISSING"|"MODEL_NOT_READY"|"RUNTIME_MISSING"=>4,
 "INPUT_MISSING"|"NO_TEXT"|"UNSUPPORTED_TEXT"|"UNSUPPORTED_MEDIA"|"TEXT_FILE_TOO_LARGE"|"UTF8_REQUIRED"|"DOCX_TOO_LARGE"|"INVALID_DOCX"|"INVALID_EPUB"|"EPUB_LOCKED"|"INVALID_PDF"|"PDF_LOCKED"|"PDF_NO_TEXT"|"PDF_TOO_HEAVY"|"INVALID_MEDIA"|"INVALID_AUDIO"|"NO_AUDIO"|"INVALID_COVER"|"INVALID_CHAPTERS"=>5,
 "CANCELLED"=>130,_=>1}}
fn code(e:&str)->&str{let c=e.split(':').next().unwrap_or("");if !c.is_empty()&&c.bytes().all(|b|b.is_ascii_uppercase()||b.is_ascii_digit()||b==b'_'){c}else{"FAILED"}}

/// Set by Ctrl+C: the running job stops and its folder goes before the process ends.
static STOP:AtomicBool=AtomicBool::new(false);
/// Ctrl+C asks for a clean end, a second one ends the process at once. Closing the console gives the clean end the five seconds Windows allows.
#[cfg(windows)] fn catch_ctrl_c(){
 use windows_sys::Win32::System::Console::{SetConsoleCtrlHandler,CTRL_BREAK_EVENT,CTRL_C_EVENT};
 unsafe extern "system" fn stop(event:u32)->windows_sys::core::BOOL{let again=STOP.swap(true,Ordering::Relaxed);if [CTRL_C_EVENT,CTRL_BREAK_EVENT].contains(&event){return (!again).into()}std::thread::sleep(Duration::from_secs(5));0}
 unsafe{SetConsoleCtrlHandler(Some(stop),1);}
}
#[cfg(not(windows))] fn catch_ctrl_c(){}

/// Where the app and its data are.
pub struct Host{resource:PathBuf,data:PathBuf}
impl Host{
 fn new()->Result<Self>{
  let resource=std::env::current_exe().ok().and_then(|p|Some(p.parent()?.to_owned())).ok_or("RUNTIME_MISSING: the folder of vang-cli is unknown")?;
  let local=std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(||Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join("AppData/Local"))).ok_or("RUNTIME_MISSING: LOCALAPPDATA is not set")?;
  Ok(Self{resource,data:local.join("studio.thanham.desktop")})
 }
 fn runtime(&self)->Runtime{Runtime::new(self.resource.clone(),PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned())}
 fn installed(&self,id:&str)->bool{self.data.join("models").join(id).join("installed.json").is_file()}
 fn need(&self,id:&str)->Result<()>{if self.installed(id){Ok(())}else{Err(format!("MODEL_MISSING: {id} is not installed. Run: vang-cli models install {id} --accept-license"))}}
 /// The app's database, for reading only. Its log is only there while the app runs or after a crash; without it the file is read as it is, since
 /// opening it the usual way would put a log next to it. Closing never moves the log into the database.
 fn app_db(&self)->Result<Option<Connection>>{
  let file=self.data.join("studio.sqlite3");if !file.is_file(){return Ok(None)}
  let open=if self.data.join("studio.sqlite3-wal").exists(){Connection::open_with_flags(&file,OpenFlags::SQLITE_OPEN_READ_ONLY)}
   else{let path:String=file.to_string_lossy().replace('\\',"/").bytes().map(|b|if b.is_ascii_alphanumeric()||b"/:._-".contains(&b){(b as char).to_string()}else{format!("%{b:02X}")}).collect();Connection::open_with_flags(format!("file:///{}?immutable=1",path.trim_start_matches('/')),OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_URI)};
  let db=open.map_err(app_data)?;db.busy_timeout(Duration::from_secs(5)).map_err(app_data)?;db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,true).map_err(app_data)?;Ok(Some(db))
 }
 fn own_voices(&self)->Result<Vec<Value>>{let Some(db)=self.app_db()? else{return Ok(Vec::new())};let mut q=db.prepare("SELECT data FROM voices ORDER BY id").map_err(app_data)?;let rows=q.query_map([],|r|r.get::<_,String>(0)).map_err(app_data)?;rows.map(|r|serde_json::from_str(&r.map_err(app_data)?).map_err(app_data)).collect()}
 fn app_row(&self,sql:&str,key:&str)->Result<Value>{let Some(db)=self.app_db()? else{return Ok(Value::Null)};let d:Option<String>=db.query_row(sql,[key],|r|r.get(0)).optional().map_err(app_data)?;d.map_or(Ok(Value::Null),|d|serde_json::from_str(&d).map_err(app_data))}
 /// The voice list that ships beside the worker.
 fn catalog(&self)->Value{fs::read_to_string(self.runtime().worker().with_file_name("voices.json")).ok().and_then(|t|serde_json::from_str(&t).ok()).unwrap_or(Value::Null)}
}
fn app_data(e:impl std::fmt::Display)->String{format!("APP_DATA: the app's voices and settings cannot be read: {e}")}

/// How a command hears that it should stop and tells how far it is (0 to 1).
pub struct Control<'a>{pub stopped:&'a dyn Fn()->bool,pub progress:&'a dyn Fn(f64)}
impl Control<'_>{
 fn go_on(&self)->Result<()>{if (self.stopped)(){Err("CANCELLED: stopped before it was done".into())}else{Ok(())}}
 /// Waits for work that cannot be interrupted. A stop leaves it behind on its thread, so it must only read; it ends with the process.
 fn wait<T:Send+'static>(&self,work:impl FnOnce()->Result<T>+Send+'static)->Result<T>{
  let (tx,rx)=mpsc::channel();std::thread::spawn(move||tx.send(work()));
  loop{match rx.recv_timeout(Duration::from_millis(100)){Ok(r)=>return r,Err(mpsc::RecvTimeoutError::Timeout)=>self.go_on()?,Err(_)=>return Err("FAILED: vang-cli hit a bug; standard error has the details".into())}}
 }
}

/// A file only this process holds and that Windows deletes with it, however it ends; an error means another process has it.
fn hold(path:&Path)->std::io::Result<File>{let mut o=fs::OpenOptions::new();o.write(true).create(true).truncate(false);#[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;const DELETE_ON_CLOSE:u32=0x0400_0000;o.share_mode(0).custom_flags(DELETE_ON_CLOSE);}o.open(path)}
/// The private folder of one command, gone with it. A killed process leaves its folder behind without the `.lock` next to it: the next start deletes that.
struct Folder{path:PathBuf,_lock:File}
impl Folder{
 fn base()->PathBuf{std::env::temp_dir().join("vang-cli")}
 fn new()->Result<Self>{
  let base=Self::base();let make=||{fs::create_dir_all(&base)?;
   // The lock is there before its folder and outlives it, so a folder without one that is held has no owner.
   for e in fs::read_dir(&base)?.flatten(){let p=e.path();if e.file_type()?.is_dir(){if fs::remove_file(p.with_extension("lock")).map_or_else(|e|e.kind()==std::io::ErrorKind::NotFound,|()|true){let _=fs::remove_dir_all(&p);}}else{let _=fs::remove_file(&p);}}
   let path=base.join(uuid::Uuid::new_v4().to_string());let lock=hold(&path.with_extension("lock"))?;fs::create_dir(&path)?;Ok::<_,std::io::Error>(Self{path,_lock:lock})};
  make().map_err(|e|format!("TEMP_FOLDER: {}: {e}",base.display()))
 }
}
impl Drop for Folder{fn drop(&mut self){let _=fs::remove_dir_all(&self.path);}}

/// The app's queue for one command: a private store on the app's models with the app's dictionary and engines, closed before its folder is deleted.
struct Session{runtime:Runtime,store:Store,_folder:Folder}
impl Session{
 fn new(host:&Host)->Result<Self>{let folder=Folder::new()?;let mut store=Store::open(&folder.path)?;store.models=host.data.join("models");
  let settings=host.app_row("SELECT data FROM settings WHERE key=?1","app")?;let mut own=json!({"dictionary":{}});for k in ["dictionary","worker_engines"]{if settings[k].is_object(){own[k]=settings[k].clone();}}store.save_settings(own)?;
  Ok(Self{runtime:host.runtime(),store,_folder:folder})}
 /// Runs everything that waits and returns the jobs `ids`, all succeeded; the first that is not ends the run. `span` is the part of the whole they are.
 fn run(&self,ids:&[String],span:(f64,f64),ctl:&Control)->Result<Vec<Value>>{std::thread::scope(|s|{
  let queue=s.spawn(||loop{if self.runtime.shutdown.load(Ordering::Relaxed)||!matches!(self.runtime.run_next(&self.store),Ok(true)){break}});
  let watch=||->Result<Vec<Value>>{let mut done=Vec::new();loop{
   ctl.go_on()?;let ended=queue.is_finished();let mut part=0.0;
   while let Some(id)=ids.get(done.len()){let j=self.store.job(id)?;match j["status"].as_str(){Some("succeeded")=>done.push(j),Some("queued"|"running")=>{part=j["progress"].as_f64().unwrap_or(0.0);break},_=>return Err(j["error"].as_str().unwrap_or("WORKER_ERROR").into())}}
   (ctl.progress)(span.0+(span.1-span.0)*(done.len() as f64+part)/ids.len() as f64);
   if done.len()==ids.len(){return Ok(done)}if ended{return Err("WORKER_PROTOCOL: the queue ended early".into())}
   std::thread::sleep(Duration::from_millis(100));}};
  let r=watch();if r.is_err(){self.runtime.shutdown.store(true,Ordering::Relaxed);}let _=queue.join();r})}
 fn enqueue(&self,kind:&str,project:Option<&str>,payload:Value)->Result<String>{Ok(self.store.enqueue(kind,project,payload)?["id"].as_str().unwrap_or("").into())}
}

/// Refuses an output that could not be written, before any work is done.
fn check_output(out:&Path,formats:&[&str],force:bool)->Result<String>{
 let format=out.extension().and_then(|e|e.to_str()).unwrap_or("").to_lowercase();if !formats.contains(&format.as_str()){return Err(format!("USAGE: the output must end in .{}",formats.join(", .")))}
 if !out.parent().is_some_and(Path::is_dir){return Err(format!("USAGE: the folder of {} does not exist",out.display()))}
 // `a.txt:b.wav` would write a hidden stream into a.txt.
 if out.file_name().is_some_and(|n|n.to_string_lossy().contains(|c|c<' '||r#"<>:"|?*"#.contains(c))){return Err(format!("USAGE: {} does not end in a file name Windows allows (none of < > : \" | ? *)",out.display()))}
 if out.is_dir(){return Err(format!("USAGE: {} is a folder",out.display()))}
 if out.exists()&&!force{return Err(exists(out))}
 let probe=out.with_file_name(format!("{}.vang.part",uuid::Uuid::new_v4()));File::options().write(true).create_new(true).open(&probe).map(drop).and_then(|()|fs::remove_file(&probe)).and_then(|()|if out.exists(){replaceable(out)}else{Ok(())}).map_err(|e|format!("OUTPUT_FAILED: {}: {e}",out.display()))?;Ok(format)
}
/// Whether a file can be renamed onto this one: not a read-only file, nor one another program holds.
fn replaceable(out:&Path)->std::io::Result<()>{if out.metadata()?.permissions().readonly(){return Err(std::io::ErrorKind::PermissionDenied.into())}#[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;const DELETE:u32=0x1_0000;File::options().access_mode(DELETE).open(out)?;}Ok(())}
fn exists(out:&Path)->String{format!("OUTPUT_EXISTS: {} already exists and was left alone; ask for it to be replaced (--force, or overwrite in MCP)",out.display())}
/// Puts the finished file in place at once. Without `force` the name is claimed right before that, so a file that came up meanwhile stays.
fn save(out:&Path,force:bool,write:impl FnOnce(&Path)->std::io::Result<()>)->Result<()>{
 let claimed=Cell::new(false);
 let r=save_over(out,|part|{write(part)?;if !force{File::options().write(true).open(part)?.sync_all()?;File::options().write(true).create_new(true).open(out)?;claimed.set(true);}Ok(())});
 r.map_err(|e|{if claimed.get(){let _=fs::remove_file(out);}if e.kind()==std::io::ErrorKind::AlreadyExists{exists(out)}else{format!("OUTPUT_FAILED: {}: {e}",out.display())}})
}
/// Copies into a new file, given up once `stopped`: a long book on a slow drive takes a while.
fn copy_unless(from:&Path,to:&Path,stopped:&dyn Fn()->bool)->std::io::Result<()>{
 let (mut input,mut out,mut buf)=(File::open(from)?,File::options().write(true).create_new(true).open(to)?,vec![0;1<<20]);
 loop{let n=input.read(&mut buf)?;if n==0{return Ok(())}if stopped(){return Err(std::io::Error::other("CANCELLED"))}out.write_all(&buf[..n])?;}
}

/// What to read: a text, or a document by its path.
#[derive(Clone)] pub enum Source{Text(String),File(PathBuf)}
pub struct Speak{pub source:Source,pub output:PathBuf,pub voice:Option<String>,pub speed:f64,pub shape:Option<String>,pub author:Option<String>,pub cover:Option<PathBuf>,pub quick:bool,pub force:bool}
fn document(path:&Path)->Result<Document>{
 if !["txt","docx","epub","pdf"].contains(&path.extension().and_then(|e|e.to_str()).unwrap_or("").to_lowercase().as_str()){return Err("UNSUPPORTED_TEXT: only .txt, .docx, .epub and .pdf files can be read".into())}
 if !path.is_file(){return Err(format!("INPUT_MISSING: {}",path.display()))}read_text(path.to_string_lossy().into_owned())
}
/// A voice for each speaker as in the app (castVoices in src/voices.ts): `first` for the first one, then presets nobody has yet, a man's after a woman's.
fn cast(chunks:&[Chunk],first:Option<&str>,voices:&[Value],catalog:&Value,ctl:&Control)->Result<Vec<(String,Option<String>)>>{
 let default=catalog["default_voice"].as_str().unwrap_or("");let kind=|id:&str|catalog["voices"].as_array().into_iter().flatten().find(|v|v["id"]==id).and_then(|v|v["description"].as_str()?.split(" · ").next());
 let mut cast:Vec<(String,Option<String>)>=Vec::new();
 for c in chunks{ctl.go_on()?;if cast.iter().any(|(s,_)|*s==c.speaker){continue}
  let voice=if cast.is_empty(){first.map(str::to_string)}else{let taken:Vec<&str>=cast.iter().map(|(_,v)|v.as_deref().unwrap_or(default)).collect();
   let free:Vec<&str>=voices.iter().filter(|v|v["kind"]!="reference").filter_map(|v|v["id"].as_str()).filter(|id|!taken.contains(id)).collect();
   free.iter().find(|id|kind(id)!=kind(taken[taken.len()-1])).or(free.first()).map(|id|id.to_string())};
  cast.push((c.speaker.clone(),voice));}
 Ok(cast)
}
pub fn speak(host:&Host,a:&Speak,ctl:&Control)->Result<Value>{
 let format=check_output(&a.output,AUDIO,a.force)?;if !(0.5..=2.0).contains(&a.speed){return Err("USAGE: the speed is a number from 0.5 to 2".into())}
 if let Some(s)=&a.shape{if format!="mp4"{return Err("USAGE: only an .mp4 has a shape".into())}if !SHAPES.contains(&s.as_str()){return Err(format!("USAGE: the shape is {}",SHAPES.join(", ")))}}
 if format!="m4b"&&(a.author.is_some()||a.cover.is_some()){return Err("USAGE: only an .m4b has an author and a cover".into())}
 let author=a.author.as_ref().map(|t|cover::author(t).filter(|_|t.len()<=cover::MAX_AUTHOR).ok_or_else(||format!("USAGE: the author is a name of at most {} bytes",cover::MAX_AUTHOR))).transpose()?;
 if let Some(f)=a.cover.as_ref().filter(|f|!f.is_file()){return Err(format!("INPUT_MISSING: {}",f.display()))}
 let voices=with_presets(host.own_voices()?,&host.runtime());let catalog=host.catalog();
 let voice=a.voice.as_ref().map(|wanted|{let key=|s:&str|script::nfc(s).to_lowercase();voices.iter().find(|v|v["id"]==wanted.as_str()).or_else(||voices.iter().find(|v|["id","name"].iter().any(|k|v[k].as_str().is_some_and(|n|key(n)==key(wanted))))).ok_or_else(||format!("VOICE_NOT_FOUND: {wanted}; `vang-cli voices` (list_voices in MCP) lists them"))}).transpose()?;
 let (source,picture,ffmpeg,is_book)=(a.source.clone(),a.cover.clone(),host.runtime().ffmpeg(),format=="m4b");let (chunks,gaps,name,written_by,picture)=ctl.wait(move||{
  let given=picture.map(|f|cover::read(&f,ffmpeg.as_deref()).map_err(|e|if e=="INVALID_COVER"{format!("{e}: {} is not a JPEG or PNG picture that can be read",f.display())}else{e})).transpose()?;
  let (d,name,book)=match source{Source::Text(text)=>(Document{text,..Document::default()},None,false),Source::File(f)=>(document(&f)?,f.file_stem().map(|s|s.to_string_lossy().into_owned()),f.extension().is_some_and(|e|e.eq_ignore_ascii_case("epub")))};
  // A piece without words is not read; the chapter it starts moves to the next one.
  let (mut chunks,mut pending)=(Vec::new(),None);for mut c in script::chunks(&d.text,book){pending=c.chapter.take().or(pending);if script::has_words(&c.text){c.chapter=pending.take();chunks.push(c);}}let gaps=script::natural_gaps(&chunks);
  // The book's own cover only when there is no other; one that cannot be read is no reason to refuse the book.
  let picture=given.or_else(||cover::jpeg(d.cover.filter(|_|is_book)?,ffmpeg.as_deref()).ok());Ok((chunks,gaps,d.title.or(name),d.author,picture))})?;
 if chunks.is_empty(){return Err("NO_TEXT: there are no words to read".into())}
 let starts=||chunks.iter().map(|c|c.chapter.clone()).collect::<Vec<_>>();
 let book=match format.as_str(){
  "m4b"=>Some(script::audiobook(&name.unwrap_or_else(||script::title_from(&chunks[0].text)),&starts())?),
  // A video shows the title above the words: none that only repeats them, and none for what stands before the first chapter.
  "mp4"=>{let (title,mut list)=script::audiobook(&name.unwrap_or_default(),&starts())?;if chunks[0].chapter.is_none()&&!list.is_empty(){list.remove(0);}Some((title,list))},
  _=>None};
 host.need("vieneu-v3")?;let session=Session::new(host)?;let store=&session.store;let dictionary=script::Dictionary::new(&store.settings()?["dictionary"]);
 if let Some(v)=voice.filter(|v|v["kind"]=="reference"){let asset=host.app_row("SELECT data FROM assets WHERE id=?1",v["reference_asset_id"].as_str().unwrap_or(""))?;let mut own=v.clone();if let Some(o)=own.as_object_mut(){o.remove("more_asset_ids");}/* only the one it reads from is needed here */own["reference_asset_id"]=store.import_asset(Path::new(asset["path"].as_str().unwrap_or(""))).map_err(|e|format!("VOICE_NOT_FOUND: the recording of this voice cannot be read: {e}"))?["id"].clone();store.save_voice(own.clone())?;
  // What was made of all the recordings needs none of them, only the one it stands beside.
  if crate::fitted::belongs(v){let mut made=v["fitted"].clone();made["from"]=json!([own["reference_asset_id"]]);store.set_fitted(v["id"].as_str().unwrap_or(""),made)?;}}
 let cast=cast(&chunks,voice.and_then(|v|v["id"].as_str()),&voices,&catalog,ctl)?;let voice_of=|speaker:&str|cast.iter().find(|(s,_)|s==speaker).and_then(|(_,v)|v.clone());
 // The project gives each job a segment to put its take on, which sets the trim the render uses.
 let mut project=store.create_project("vang-cli")?;let pid=project["id"].as_str().unwrap_or("").to_string();
 project["segments"]=chunks.iter().enumerate().map(|(i,c)|json!({"id":i.to_string(),"text":c.text,"speaker":c.speaker,"voice_id":voice_of(&c.speaker),"gap_ms":gaps[i],"takes":[],"selected_take_id":null,"trim_start_ms":0,"trim_end_ms":null,"fade_in_ms":0,"fade_out_ms":0,"gain_db":0})).collect();store.save_project(project)?;
 let ids=chunks.iter().enumerate().map(|(i,c)|{ctl.go_on()?;session.enqueue("tts",Some(&pid),json!({"segment_id":i.to_string(),"text":script::normalize(&c.text,&dictionary),"voice_id":voice_of(&c.speaker),"speed":a.speed,"careful":!a.quick}))}).collect::<Result<Vec<_>>>()?;
 let takes=session.run(&ids,(0.0,0.95),ctl)?;let project=store.load_project(&pid)?;
 let mut render=json!({"segments":project["segments"],"normalize":true,"format":format,"video":a.shape});let mut marks=0;
 if format=="m4b"{if let Some(a)=author.or(written_by){render["author"]=json!(a);}if let Some(p)=picture{render["cover_asset_id"]=store.keep_cover(&p,"cover.jpg")?["id"].clone();}}
 if let Some((title,list))=book{marks=list.len();if let Some(t)=title{render["title"]=json!(t);}render["chapters"]=list.into_iter().map(|(index,title)|json!({"index":index,"title":title})).collect();}
 let done=session.run(&[session.enqueue("render",None,render)?],(0.95,1.0),ctl)?.remove(0);let from=done["result"]["path"].as_str().ok_or("WORKER_PROTOCOL: no output")?;
 save(&a.output,a.force,|part|copy_unless(Path::new(from),part,ctl.stopped)).map_err(|e|ctl.go_on().err().unwrap_or(e))?;
 Ok(json!({"output":a.output,"duration_ms":done["result"]["duration_ms"],"segments":chunks.len(),"chapters":marks,"voices":cast.into_iter().map(|(s,v)|json!({"speaker":s,"voice":v.or_else(||catalog["default_voice"].as_str().map(str::to_string))})).collect::<Vec<_>>(),"warning":doubts(&project["segments"],&takes)}))
}
/// Where the engine may have said words too often or wrong even after it read the piece again, for a person or an agent to listen to; null when nowhere. Times only: words of a document do not belong in a terminal or in what an agent is told.
fn doubts(segments:&Value,jobs:&[Value])->Value{
 let (mut at,mut twice,mut wrong,mut once)=(0.0,Vec::new(),Vec::new(),None);
 for (s,j) in segments.as_array().into_iter().flatten().zip(jobs){let r=&j["result"];
  let t=(at/1000.0) as u64;for (key,places) in [("doubtful",&mut twice),("misread",&mut wrong)]{if r[key].as_array().is_some_and(|d|!d.is_empty()){places.push(format!("{}:{:02}",t/60,t%60));}}if r["careful"]==false{once=Some(r["reading_check"].as_str().unwrap_or(""));}
  at+=s["trim_end_ms"].as_f64().or(r["duration_ms"].as_f64()).unwrap_or(0.0)-s["trim_start_ms"].as_f64().unwrap_or(0.0)+s["gap_ms"].as_f64().unwrap_or(0.0);}
 let mut said:Vec<String>=[("words may be repeated",twice),("a word may be misread",wrong)].into_iter().filter(|(_,places)|!places.is_empty()).map(|(what,places)|format!("{what} in the passage from {}; listen to it, and read it again if so",places.join(", "))).collect();
 let pack=|is:&str|format!("every sentence was read only once: the pack that compares readings {is}. Get it with: vang-cli models install reading-check --accept-license. Or read the quick way on purpose");
 match once{None=>{},Some("missing")=>said.push(pack("is not installed")),Some("damaged")=>said.push(pack("is damaged or out of date")),Some("failed")=>said.push("every sentence was read only once: the pack that compares readings is installed but could not be opened this time, for example for want of memory. Close other programs and read it again. Or read the quick way on purpose".into()),Some(_)=>said.push("some passages were read only once: the careful way did not run on this computer".into())}
 if said.is_empty(){Value::Null}else{json!(said.join(". "))}
}

/// So many rows with doubtful words are named in an answer; the count is of all.
const DOUBTFUL_ROWS:usize=50;
/// How many words the second hearing is unsure of and in which rows, counted from 1 like the cues of an .srt. Not the words: what was said stays in the file the caller asked for.
fn unsure(transcript:&Value)->Value{
 let words=|r:&Value|r["doubt"].as_array().map_or(0,Vec::len);let all=||transcript.as_array().into_iter().flatten();
 json!({"count":all().map(words).sum::<usize>(),"rows":all().enumerate().filter(|(_,r)|words(r)>0).take(DOUBTFUL_ROWS).map(|(i,r)|json!({"row":i+1,"start_ms":r["start_ms"].as_f64().unwrap_or(0.0) as u64,"count":words(r)})).collect::<Vec<_>>()})
}
/// The same for a person: the first ten places.
fn unsure_line(d:&Value)->Option<String>{
 let n=d["count"].as_u64().filter(|n|*n>0)?;let rows=d["rows"].as_array()?;
 let places:Vec<String>=rows.iter().take(10).map(|r|{let t=r["start_ms"].as_u64().unwrap_or(0)/1000;format!("{}:{:02}",t/60,t%60)}).collect();
 Some(format!("doubtful words: {n}; listen again at {}{}",places.join(", "),if rows.len()>10{", ..."}else{""}))
}

pub struct Transcribe{pub input:PathBuf,pub output:PathBuf,pub speakers:bool,pub force:bool}
pub fn transcribe(host:&Host,a:&Transcribe,ctl:&Control)->Result<Value>{
 let format=check_output(&a.output,TEXT,a.force)?;if !a.input.is_file(){return Err(format!("INPUT_MISSING: {}",a.input.display()))}
 // The model the app picks (sttDefault in src/models.ts): the large one from 14 GB of memory on, else whichever is there.
 let (large,small)=("whisper-turbo","whisper-small");let best=if total_memory_mb().as_u64().is_some_and(|mb|mb>=14_336){[large,small]}else{[small,large]};
 let model=best.into_iter().find(|m|host.installed(m)).unwrap_or(best[0]);host.need(model)?;if a.speakers{host.need("diarization")?;}
 // Vietnamese is heard a second time whenever that model is there, as in the app.
 let hear=host.installed("zipformer-vi");
 let session=Session::new(host)?;
 // shortcut: the recording is copied into the private folder, as the app copies what it imports; hand the worker the original once big videos make that hurt
 let asset=session.store.keep_asset_unless(&a.input,ctl.stopped)?;
 let job=session.enqueue("stt",None,json!({"asset_id":asset["id"],"model_id":model,"language":"vi","hear":hear,"diarize":a.speakers}))?;let result=session.run(&[job],(0.0,1.0),ctl)?.remove(0)["result"].take();
 let rows:Vec<script::Row>=result["transcript"].as_array().into_iter().flatten().map(|r|{let start=r["start_ms"].as_f64().unwrap_or(0.0) as u64;script::Row{start_ms:start,end_ms:(r["end_ms"].as_f64().unwrap_or(0.0) as u64).max(start+1),text:r["text"].as_str().unwrap_or("").into(),speaker:r["speaker"].as_u64()}}).collect();
 if rows.is_empty(){return Err("NO_SPEECH: nothing is said in this recording".into())}
 let text=script::subtitles(&rows,&format);save(&a.output,a.force,|part|fs::write(part,&text))?;
 let speakers:std::collections::BTreeSet<_>=rows.iter().filter_map(|r|r.speaker).collect();
 let heard=hear&&result["hear_error"].is_null();
 Ok(json!({"output":a.output,"model":model,"rows":rows.len(),"speakers":if a.speakers{json!(speakers.len())}else{Value::Null},"second_hearing":heard,"doubtful":if heard{unsure(&result["transcript"])}else{Value::Null},"warning":match(result["diarize_error"].as_str(),result["hear_error"].as_str()){(None,None)=>None,(speakers,hear)=>Some([speakers.map(|e|format!("the speakers could not be told apart: {e}")),hear.map(|e|format!("the second hearing did not run, so the words are Whisper's alone: {e}"))].into_iter().flatten().collect::<Vec<_>>().join("; "))}}))
}

pub fn voices(host:&Host)->Result<Value>{
 let catalog=host.catalog();let about=|id:&Value|catalog["voices"].as_array().into_iter().flatten().find(|v|v["id"]==*id).map_or(Value::Null,|v|v["description"].clone());
 Ok(json!({"default":catalog["default_voice"],"voices":with_presets(host.own_voices()?,&host.runtime()).iter().map(|v|json!({"id":v["id"],"name":v["name"],"kind":if v["kind"]=="reference"{"own"}else{"preset"},"description":about(&v["id"])})).collect::<Vec<_>>()}))
}
fn model_list(host:&Host)->Value{models(&host.data,&host.runtime()).into_iter().map(|m|json!({"id":m["id"],"name":m["name"],"installed":m["installed"],"license":m["license"]})).collect()}
pub fn status(host:&Host)->Value{
 let runtime=host.runtime().status();let is=|k:&str|runtime[k]==true;let worker=is("worker_ready")&&(is("python_ready")||is("native_worker_ready"));let whisper=host.installed("whisper-small")||host.installed("whisper-turbo");
 json!({"version":env!("CARGO_PKG_VERSION"),"ready":{"speak":worker&&is("ffmpeg_ready")&&host.installed("vieneu-v3"),"transcribe":worker&&is("ffmpeg_ready")&&whisper,"speakers":worker&&whisper&&host.installed("diarization")},
  "runtime":{"worker":worker,"ffmpeg":is("ffmpeg_ready"),"folder":host.resource},"data_folder":host.data,"models":model_list(host)})
}
/// Held while `models install` downloads this model.
fn install_lock(id:&str)->PathBuf{Folder::base().join(format!("install-{id}.lock"))}
/// Whether a vang-cli downloads this model right now, for the app: both would write the same partial files.
pub fn downloading(id:&str)->bool{const SHARING_VIOLATION:i32=32;File::open(install_lock(id)).is_err_and(|e|e.raw_os_error()==Some(SHARING_VIOLATION))}
fn install(host:&Host,id:&str,accepted:bool,ctl:&Control)->Result<Value>{
 let Some((_,_,_,license))=MODELS.iter().find(|m|m.0==id) else{return Err(format!("INVALID_MODEL: {id}; `vang-cli models` lists them"))};
 let there=||model_list(host).as_array().is_some_and(|l|l.iter().any(|m|m["id"]==id&&m["installed"]==true));if there(){return Ok(json!({"id":id,"installed":true,"downloaded":false}))}
 if !accepted{return Err(format!("LICENSE_NOT_ACCEPTED: {id} comes under this licence: {license}. Add --accept-license to accept it."))}
 let session=Session::new(host)?;let _one=hold(&install_lock(id)).map_err(|_|format!("MODEL_BUSY: another vang-cli is downloading {id}"))?;
 // Both would write the same partial files. A crash of the app leaves its job as running until the app starts again.
 if !host.app_row("SELECT data FROM jobs WHERE kind='model_download' AND status IN ('queued','running') AND json_extract(data,'$.payload.model_id')=?1",id)?.is_null(){return Err(format!("MODEL_BUSY: the app is downloading {id}, or was when it last ended; open the app to see"))}
 let payload=pack::download_payload(&host.data,&host.runtime().worker().with_file_name("models.json"),id,true)?;let job=session.enqueue("model_download",None,payload)?;session.run(&[job],(0.0,1.0),ctl)?;
 Ok(json!({"id":id,"installed":there(),"downloaded":true}))
}

/// Splits arguments into plain ones and options: `values` take the next argument or what follows `=`, `flags` take none.
fn options(args:&[String],values:&[&str],flags:&[&str])->Result<(Vec<String>,HashMap<String,String>)>{
 let (mut plain,mut found)=(Vec::new(),HashMap::new());let mut it=args.iter();
 while let Some(a)=it.next(){
  if a=="--"{plain.extend(it.by_ref().cloned());break}if a=="-"||!a.starts_with('-'){plain.push(a.clone());continue}
  let (name,given)=match a.split_once('='){Some((n,v)) if n.starts_with("--")=>(n,Some(v.to_string())),_=>(a.as_str(),None)};let name=if name=="-o"{"--output"}else{name};
  let value=if values.contains(&name){given.or_else(||it.next().cloned()).ok_or_else(||format!("USAGE: {name} needs a value"))?}else if given.is_none()&&(flags.contains(&name)||name=="--json"){String::new()}else{return Err(format!("USAGE: unknown option {a}; `vang-cli --help` lists them"))};
  if found.insert(name.to_string(),value).is_some(){return Err(format!("USAGE: {name} is given twice"))}}
 Ok((plain,found))
}
fn absolute(p:&str)->Result<PathBuf>{std::path::absolute(p).map_err(|e|format!("USAGE: {p:?} is not a path: {e}"))}
fn stdin_text()->Result<String>{let mut b=Vec::new();std::io::stdin().lock().take(docx::MAX_TEXT as u64+1).read_to_end(&mut b).map_err(|e|format!("INPUT_MISSING: standard input: {e}"))?;if b.len()>docx::MAX_TEXT{return Err("TEXT_FILE_TOO_LARGE".into())}String::from_utf8(b).map(|s|s.trim_start_matches('\u{feff}').to_owned()).map_err(|_|"UTF8_REQUIRED: standard input is not UTF-8; save the text to a file and use --file".into())}

/// Runs one command and returns its result with the lines a person reads.
fn run(args:&[String])->Result<(Value,String)>{
 let host=Host::new()?;let last=Cell::new(0);
 let progress=|p:f64|{let tenth=(p*10.0) as i32;if tenth>last.get(){last.set(tenth);let _=writeln!(std::io::stderr(),"{}%",tenth*10);}};
 let ctl=Control{stopped:&||STOP.load(Ordering::Relaxed),progress:&progress};let output=|o:&HashMap<String,String>|absolute(o.get("--output").ok_or("USAGE: say where to write with -o OUT")?);
 let none=|plain:&[String]|plain.first().map_or(Ok(()),|p|Err(format!("USAGE: unexpected argument {p:?}")));let yes=|b:bool|if b{"ready"}else{"not ready"};
 match args[0].as_str(){
  "speak"=>{let (plain,o)=options(&args[1..],&["--file","--output","--voice","--speed","--shape","--author","--cover"],&["--quick","--force"])?;let output=output(&o)?;
   check_output(&output,AUDIO,o.contains_key("--force"))?; // before waiting for standard input
   let source=match (plain.as_slice(),o.get("--file")){([],Some(f))=>Source::File(absolute(f)?),([t],None)=>if t=="-"{Source::Text(stdin_text()?)}else{Source::Text(t.clone())},_=>return Err("USAGE: give one TEXT (in quotes), --file F, or - for standard input".into())};
   let speed=o.get("--speed").map_or(Ok(1.0),|s|s.parse().map_err(|_|"USAGE: the speed is a number from 0.5 to 2".to_string()))?;catch_ctrl_c();
   let r=speak(&host,&Speak{source,output,voice:o.get("--voice").cloned(),speed,shape:o.get("--shape").cloned(),author:o.get("--author").cloned(),cover:o.get("--cover").map(|f|absolute(f)).transpose()?,quick:o.contains_key("--quick"),force:o.contains_key("--force")},&ctl)?;if let Some(w)=r["warning"].as_str(){let _=writeln!(std::io::stderr(),"warning: {w}");}let line=format!("{} ({:.1} s)",r["output"].as_str().unwrap_or(""),r["duration_ms"].as_f64().unwrap_or(0.0)/1000.0);Ok((r,line))},
  "transcribe"=>{let (plain,o)=options(&args[1..],&["--output"],&["--speakers","--force"])?;let [input]=plain.as_slice() else{return Err("USAGE: give one recording to transcribe".into())};catch_ctrl_c();
   let r=transcribe(&host,&Transcribe{input:absolute(input)?,output:output(&o)?,speakers:o.contains_key("--speakers"),force:o.contains_key("--force")},&ctl)?;if let Some(w)=r["warning"].as_str(){let _=writeln!(std::io::stderr(),"warning: {w}");}if let Some(d)=unsure_line(&r["doubtful"]){let _=writeln!(std::io::stderr(),"{d}");}let line=r["output"].as_str().unwrap_or("").to_string();Ok((r,line))},
  "voices"=>{let (plain,_)=options(&args[1..],&[],&[])?;none(&plain)?;let v=voices(&host)?;let lines=v["voices"].as_array().into_iter().flatten().map(|x|format!("{}{}{}",x["id"].as_str().unwrap_or(""),if x["name"]==x["id"]{String::new()}else{format!("  {}",x["name"].as_str().unwrap_or(""))},if x["kind"]=="own"{"  (your own)".into()}else{format!("  {}{}",x["description"].as_str().unwrap_or(""),if x["id"]==v["default"]{"  (default)"}else{""})})).collect::<Vec<_>>().join("\n");Ok((v,lines))},
  "models"=>{let (plain,o)=options(&args[1..],&[],&["--accept-license"])?;match plain.iter().map(String::as_str).collect::<Vec<_>>().as_slice(){
   []=>{let l=model_list(&host);let lines=l.as_array().into_iter().flatten().map(|m|format!("{:<20}{:<15}{}",m["id"].as_str().unwrap_or(""),if m["installed"]==true{"installed"}else{"not installed"},m["name"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n");Ok((json!({"models":l}),lines))},
   ["install",id]=>{catch_ctrl_c();let r=install(&host,id,o.contains_key("--accept-license"),&ctl)?;Ok((r,format!("{id} is installed")))},
   _=>Err("USAGE: vang-cli models, or vang-cli models install ID --accept-license".into())}},
  "status"=>{let (plain,_)=options(&args[1..],&[],&[])?;none(&plain)?;let s=status(&host);let r=&s["ready"];let line=format!("Vang {}\nspeak       {}\ntranscribe  {}\nspeakers    {}\nmodels in   {}",env!("CARGO_PKG_VERSION"),yes(r["speak"]==true),yes(r["transcribe"]==true),yes(r["speakers"]==true),host.data.join("models").display());Ok((s,line))},
  other=>Err(format!("USAGE: unknown command {other:?}; `vang-cli --help` lists them"))
 }
}
/// The whole program; returns its exit code.
pub fn main()->i32{
 let mut args=Vec::new();for a in std::env::args_os().skip(1){match a.into_string(){Ok(a)=>args.push(a),Err(_)=>{let _=writeln!(std::io::stderr(),"error: USAGE: an argument is not valid Unicode");return 2}}}
 // not for people: see `pdf::read`
 if let [a,file]=args.as_slice(){if a=="read-pdf"{let r=pdf::answer(file);let _=writeln!(std::io::stdout(),"{r}");return i32::from(r["error"].is_string())}}
 let ours=args.iter().take_while(|a|*a!="--");let (json,help)=(ours.clone().any(|a|a=="--json"),ours.clone().any(|a|a=="--help"||a=="-h")||args.first().is_some_and(|a|a=="help"));
 let print=|text:&str|{let mut out=std::io::stdout().lock();let _=writeln!(out,"{text}").and_then(|()|out.flush());};
 if help{print(HELP.trim_end());return 0}
 match args.first().map(String::as_str){None=>{let _=write!(std::io::stderr(),"{HELP}");return 2},Some("--version"|"-V")=>{print(concat!("vang-cli ",env!("CARGO_PKG_VERSION")));return 0},_=>{}}
 let done=if args[0]=="mcp"{catch_ctrl_c();match args.get(1){None=>Host::new().and_then(|h|mcp::serve(&h,&||STOP.load(Ordering::Relaxed))).map(|()|None),Some(a)=>Err(format!("USAGE: unexpected argument {a:?}"))}}else{run(&args).map(Some)};
 match done{
  Ok(r)=>{if let Some((v,lines))=r{print(&if json{v.to_string()}else{lines});}0}
  Err(e)=>{let _=writeln!(std::io::stderr(),"error: {e}");if json{print(&json!({"error":{"code":code(&e),"message":e}}).to_string());}exit_code(&e)}}
}

#[cfg(test)] mod tests{use super::*;
 #[test] fn options_are_split_from_the_text(){
  let o=|a:&[&str]|options(&a.iter().map(|s|s.to_string()).collect::<Vec<_>>(),&["--output","--speed"],&["--force"]);
  let (plain,found)=o(&["xin chào","-o","a.wav","--speed=1.5","--force","--","--force","-"]).unwrap();assert_eq!(plain,["xin chào","--force","-"]);assert_eq!((found["--output"].as_str(),found["--speed"].as_str(),found.len()),("a.wav","1.5",3));
  for bad in [&["-o"][..],&["--nope"],&["--force=1"],&["-x"],&["--force","--force"]]{assert!(o(bad).unwrap_err().starts_with("USAGE: "),"{bad:?}");}
 }
 #[test] fn a_doubtful_reading_is_named_with_its_place(){
  let seg=|end:Value|json!({"trim_start_ms":100.0,"trim_end_ms":end,"gap_ms":300});let segments=json!([seg(json!(60_100.0)),seg(Value::Null),seg(Value::Null)]);let job=|d:Value|json!({"result":{"duration_ms":2000,"doubtful":d}});
  assert_eq!(doubts(&segments,&[job(Value::Null),job(Value::Null),job(Value::Null)]),Value::Null);
  assert_eq!(doubts(&segments,&[job(Value::Null),job(json!(["Xin chào."])),job(json!(["Đi, đi."]))]),"words may be repeated in the passage from 1:00, 1:02; listen to it, and read it again if so");
  let misread=json!({"result":{"duration_ms":2000,"misread":["chiếu"],"careful":true}});
  assert_eq!(doubts(&segments,&[misread.clone(),job(json!(["Đi, đi."]))]),"words may be repeated in the passage from 1:00; listen to it, and read it again if so. a word may be misread in the passage from 0:00; listen to it, and read it again if so");
  assert_eq!(doubts(&segments,&[json!({"result":{"duration_ms":2000,"careful":false}})]),"some passages were read only once: the careful way did not run on this computer");
  for (why,says) in [("missing","is not installed"),("damaged","is damaged or out of date")]{let said=doubts(&segments,&[json!({"result":{"duration_ms":2000,"careful":false,"reading_check":why}})]);assert!(said.as_str().unwrap().contains(says)&&said.as_str().unwrap().contains("vang-cli models install reading-check --accept-license"),"{said}");}
  let said=doubts(&segments,&[json!({"result":{"duration_ms":2000,"careful":false,"reading_check":"failed"}})]);assert!(said.as_str().unwrap().contains("could not be opened this time")&&!said.as_str().unwrap().contains("models install"),"{said}");
 }
 #[test] fn a_name_that_appears_during_the_work_is_not_replaced(){
  let dir=tempfile::tempdir().unwrap();let out=dir.path().join("a.txt");let left=||fs::read_dir(dir.path()).unwrap().count();
  let late=save(&out,false,|p|{fs::write(&out,"theirs")?;fs::write(p,"ours")});assert_eq!((code(&late.unwrap_err()),fs::read_to_string(&out).unwrap().as_str(),left()),("OUTPUT_EXISTS","theirs",1));
  assert!(save(&out,true,|_|Err(std::io::Error::other("disk"))).is_err());assert_eq!((fs::read_to_string(&out).unwrap().as_str(),left()),("theirs",1));
  save(&out,true,|p|fs::write(p,"ours")).unwrap();assert_eq!((fs::read_to_string(&out).unwrap().as_str(),left()),("ours",1));
  fs::remove_file(&out).unwrap();save(&out,false,|p|fs::write(p,"new")).unwrap();assert_eq!((fs::read_to_string(&out).unwrap().as_str(),left()),("new",1));
 }
 #[test] fn each_speaker_gets_a_voice_nobody_has(){
  let catalog=json!({"default_voice":"M1","voices":[{"id":"M1","description":"Nam · Bắc · x"},{"id":"M2","description":"Nam · Bắc · x"},{"id":"F1","description":"Nữ · Bắc · x"}]});
  let voices:Vec<Value>=["M1","M2","F1"].iter().map(|v|json!({"id":v,"kind":"preset"})).collect();let chunks:Vec<Chunk>=["A","B","A","C","D"].iter().map(|s|Chunk{scene:false,speaker:s.to_string(),text:"x".into(),chapter:None}).collect();
  let ctl=Control{stopped:&||false,progress:&|_|()};let v=|s:&str|Some(s.to_string());assert_eq!(cast(&chunks,None,&voices,&catalog,&ctl).unwrap().into_iter().map(|c|c.1).collect::<Vec<_>>(),[None,v("F1"),v("M2"),None]);
  assert_eq!(cast(&chunks[..2],Some("F1"),&voices,&catalog,&ctl).unwrap()[1].1,v("M1"));
 }
 #[test] fn a_copy_that_is_stopped_leaves_nothing_beside_the_output(){
  let d=tempfile::tempdir().unwrap();let (from,out)=(d.path().join("from"),d.path().join("a.wav"));fs::write(&from,vec![7;5<<20]).unwrap();let left=||fs::read_dir(d.path()).unwrap().count();
  let read=Cell::new(0);let stop=||{read.set(read.get()+1);read.get()>2};assert!(save(&out,false,|part|copy_unless(&from,part,&stop)).unwrap_err().contains("CANCELLED"));assert_eq!((read.get(),left()),(3,1));
  save(&out,false,|part|copy_unless(&from,part,&||false)).unwrap();assert_eq!((left(),fs::read(&out).unwrap()==fs::read(&from).unwrap()),(2,true));
 }
 #[test] fn the_app_sees_what_vang_cli_downloads(){
  let id=format!("test-{}",uuid::Uuid::new_v4());assert!(!downloading(&id));fs::create_dir_all(Folder::base()).unwrap();let one=hold(&install_lock(&id)).unwrap();assert_eq!(downloading(&id),cfg!(windows));drop(one);assert!(!downloading(&id));
 }
}
