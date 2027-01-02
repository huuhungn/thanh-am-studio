use crate::{engine::{self,Engine},store::{Result,Store}};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{fs,io::{BufRead,BufReader,Write},path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,Mutex,OnceLock,mpsc::{Receiver,RecvTimeoutError},atomic::{AtomicBool,AtomicU64,AtomicUsize,Ordering}},thread,time::{Duration,Instant}};
#[cfg(windows)] use std::os::windows::process::CommandExt;

pub const MODELS:&[(&str,&str,&str,&str)] = &[("vieneu-v3","VieNeu v3 Turbo","tts","Apache-2.0"),("whisper-small","Whisper Small","stt","MIT"),("whisper-turbo","Whisper Large v3 Turbo","stt","MIT"),("reading-check","viet-asr + PhoWhisper Small","tts","Apache-2.0, BSD-3-Clause"),("diarization","Phân biệt người nói (pyannote + CAM++)","stt","MIT, Apache-2.0"),("zipformer-vi","Zipformer Vietnamese (VietASR)","stt","Apache-2.0"),("htdemucs","Tách giọng và nhạc nền (HTDemucs)","separation","Mã MIT; trọng số chưa rõ giấy phép (huấn luyện trên MusDB-HQ, chỉ cho nghiên cứu, và 800 bài hát chưa công bố)"),("separation-runtime","Gói chạy tách nhạc nền (Python + PyTorch)","runtime","BSD-3-Clause (PyTorch), MIT (Demucs), Giấy phép Phần mềm Đơn giản của Intel (oneMKL), Apache-2.0 kèm ngoại lệ LLVM (LLVM OpenMP), PSF-2.0 (Python)")];
/// Queued TTS jobs share one worker process so the model loads once (~13 s on CPU).
pub const TTS_BATCH:usize=32;
/// Folders in `jobs` that belong to `Runtime::speak` or to a recording being kept, which no job names.
pub(crate) const READING:&str="read-";
/// Workers join a kill-on-close job object so a crashed or killed app never leaves Python running.
#[cfg(windows)] fn worker_job()->usize{static JOB:std::sync::OnceLock<usize>=std::sync::OnceLock::new();*JOB.get_or_init(||unsafe{use windows_sys::Win32::System::JobObjects::*;let h=CreateJobObjectW(std::ptr::null(),std::ptr::null());let mut info:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=std::mem::zeroed();info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;SetInformationJobObject(h,JobObjectExtendedLimitInformation,&info as *const _ as *const _,std::mem::size_of_val(&info) as u32);h as usize})}
/// A job object of its own per worker, nested in the global one: ending or cancelling a worker takes down everything it started.
pub(crate) struct Job(usize);
#[cfg(windows)] impl Job{
 /// `memory`: the bytes all its processes may use together, 0 for any.
 pub(crate) fn new(memory:usize)->Self{unsafe{use windows_sys::Win32::System::JobObjects::*;let h=CreateJobObjectW(std::ptr::null(),std::ptr::null());let mut info:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=std::mem::zeroed();info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE|if memory>0{JOB_OBJECT_LIMIT_JOB_MEMORY}else{0};info.JobMemoryLimit=memory;SetInformationJobObject(h,JobObjectExtendedLimitInformation,&info as *const _ as *const _,std::mem::size_of_val(&info) as u32);Job(h as usize)}}
 /// The global job first, then this one: a process can join a job nested inside the one it is already in, not the other way round.
 pub(crate) fn adopt(&self,c:&std::process::Child){unsafe{use std::os::windows::io::AsRawHandle;use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;AssignProcessToJobObject(worker_job() as _,c.as_raw_handle() as _);AssignProcessToJobObject(self.0 as _,c.as_raw_handle() as _);}}
 pub(crate) fn kill(&self){unsafe{windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0 as _,1);}}
}
#[cfg(windows)] impl Drop for Job{fn drop(&mut self){unsafe{windows_sys::Win32::Foundation::CloseHandle(self.0 as _);}}}
#[cfg(not(windows))] impl Job{pub(crate) fn new(_:usize)->Self{Job(0)}pub(crate) fn adopt(&self,_:&std::process::Child){}pub(crate) fn kill(&self){}}
/// Keeps Windows from sleeping (the screen may still turn off) while a worker runs. The request belongs to the
/// calling thread, and the queue runs every worker on its one thread.
pub struct Awake;
impl Awake{pub fn hold()->Self{#[cfg(windows)] unsafe{use windows_sys::Win32::System::Power::*;SetThreadExecutionState(ES_CONTINUOUS|ES_SYSTEM_REQUIRED);}Awake}}
impl Drop for Awake{fn drop(&mut self){#[cfg(windows)] unsafe{use windows_sys::Win32::System::Power::*;SetThreadExecutionState(ES_CONTINUOUS);}}}
/// Usable physical memory in MiB (`ullTotalPhys`), or null when the call fails or off Windows. Total, never available memory: the status is polled and a changing value would re-render the page.
#[cfg(windows)] pub fn total_memory_mb()->Value{use windows_sys::Win32::System::SystemInformation::*;let mut m=MEMORYSTATUSEX{dwLength:std::mem::size_of::<MEMORYSTATUSEX>() as u32,..Default::default()};if unsafe{GlobalMemoryStatusEx(&mut m)}!=0{json!(m.ullTotalPhys/1_048_576)}else{Value::Null}}
#[cfg(not(windows))] pub fn total_memory_mb()->Value{Value::Null}
/// A plain-language cause for the Windows crash codes a worker most often dies with.
pub fn exit_hint(code:Option<i32>)->&'static str{match code.map(|c|c as u32){
 Some(0xC000001D)=>"CPU của máy có thể thiếu tập lệnh mà engine cần (ví dụ AVX); hay gặp trên CPU đời cũ. ",
 Some(0xC0000017)|Some(0xC00000FD)=>"Máy hết bộ nhớ. Đóng bớt ứng dụng rồi thử lại. ",
 Some(0xC0000005)|Some(0xC0000409)=>"Engine dừng đột ngột. Thử lại; nếu lặp lại, hãy gửi kèm worker.log khi báo lỗi. ",
 _=>""}}
/// A running worker. Dropping it ends it and everything it started, so that nothing holds its files open.
struct Process{child:std::process::Child,job:Job,input:Option<std::process::ChildStdin>,lines:Receiver<String>,
 /// For the kept reader: the idle seconds after which it ends by itself, and the mark that it is at work. None for a worker of one request.
 kept:Option<(u64,Arc<AtomicBool>)>,since:Instant}
impl Process{fn tell(&mut self,line:&str)->std::io::Result<()>{match &mut self.input{Some(i)=>writeln!(i,"{line}"),None=>Ok(())}}}
impl Drop for Process{fn drop(&mut self){self.job.kill();let _=self.child.kill();let _=self.child.wait();if let Some((_,busy))=&self.kept{busy.store(false,Ordering::SeqCst);}}}
/// With more takes waiting than a reading asks for ahead (`AHEAD` in `App.tsx`) a whole project is being made: nobody listens in, and giving the sound
/// out while it is made costs time.
const AHEAD:usize=8;
/// The take being made, as far as its sound is there already, and the job somebody listens to (`Runtime::hear`).
#[derive(Default)] struct Heard{job:String,bits:Vec<Vec<u8>>,to:Option<(String,Hear)>}
pub type Hear=Box<dyn FnMut(Vec<u8>)+Send>;
/// Seconds the kept reader waits for the next reading when it does not stay as long as Vang runs.
const SPARE:u64=300;
pub struct Runtime {pub resource:PathBuf,pub source:PathBuf,pub shutdown:AtomicBool,matching:AtomicUsize,rust_ops:&'static [&'static str],
 /// The kept reader while no reading uses it: a native worker that holds the speech engine, so that a voice begins at once.
 reader:Mutex<Option<Process>>,/// It is at work, or being started.
 busy:Arc<AtomicBool>,/// Its reading is being called off: it is free in a moment.
 ending:AtomicBool,/// The idle seconds it may stay; 0 keeps none (the command line, and until `keep_reader`).
 keep:AtomicU64,/// Too little memory for the kept reader beside a comparison of readings (3.6 GB together).
 small:bool,heard:Mutex<Heard>,/// The thread of `start`, asleep while no job waits.
 queue:OnceLock<thread::Thread>}
/// Whether the voice stays in memory as long as Vang runs: for the key that reads anywhere, when the user wants it, or has not said and
/// the computer has about 12 GB or more (`ROOMY`).
pub fn reader_stays(settings:&Value)->bool{!crate::read::hotkey_of(settings).is_empty()&&settings["keep_reader"].as_bool().unwrap_or_else(||total_memory_mb().as_u64().is_some_and(|m|m>=ROOMY))}
const ROOMY:u64=12_000;
fn required(v:&Value,k:&str)->Result<String>{v[k].as_str().filter(|x|!x.is_empty()).map(str::to_string).ok_or_else(||format!("INVALID_PAYLOAD: {k}"))}
fn model_path(s:&Store,id:&str)->Result<PathBuf>{if !MODELS.iter().any(|m|m.0==id){return Err("INVALID_MODEL".into())}Ok(s.models.join(id))}
/// Imports a TTS or render output (and a take's reading before its speed change) as assets; the job folder keeps no second copy.
fn import_output(s:&Store,out:&Path,result:&mut Value)->Result<()>{let path=validate_output(out,Path::new(&required(result,"path")?))?;let a=s.keep_asset(&path)?;let _=fs::remove_file(&path);result["asset_id"]=a["id"].clone();result["path"]=a["path"].clone();if let Some(raw)=result.as_object_mut().and_then(|o|o.remove("raw_path")){/* the take works without it (fitted with a second stretch) */if let Some(a)=raw.as_str().and_then(|r|validate_output(out,Path::new(r)).ok()).and_then(|r|{let a=s.keep_asset(&r).ok()?;let _=fs::remove_file(&r);Some(a)}){result["raw_asset_id"]=a["id"].clone();}}Ok(())}
/// How long an end of a clip fades: as its passage says, and 5 ms at a cut, which would click if it stopped in the middle of a wave.
fn end_fade(own:&Value,cut:bool)->f64{own.as_f64().filter(|ms|*ms>0.0).unwrap_or(if cut{5.0}else{0.0})}
/// Puts on a clip of a video the words of its segment and when each is said, as the lit line of the app has them: where the self-check heard them, else shared out over the speech.
fn spoken(clip:&mut Value,seg:&Value){
 let take=seg["takes"].as_array().and_then(|t|t.iter().find(|t|t["id"]==seg["selected_take_id"])).unwrap_or(&Value::Null);let check=&take["check"];
 let heard:Vec<(String,f64)>=check["words"].as_array().filter(|_|check["error"].is_null()).into_iter().flatten().filter_map(|w|Some((w["text"].as_str()?.to_string(),w["start_ms"].as_f64()?))).collect();
 let end=take["speech_end_ms"].as_f64().or(take["duration_ms"].as_f64()).unwrap_or(0.0);
 clip["words"]=crate::script::shown_parts(seg["text"].as_str().unwrap_or(""),&heard,take["speech_start_ms"].as_f64().unwrap_or(0.0),end).into_iter().map(|(text,at)|at.map_or_else(||json!({"text":text}),|at|json!({"text":text,"start_ms":at}))).collect();clip["speech_end_ms"]=json!(end);
}
/// Title and chapters of an M4B or MP4 render: at most 1,000 chapters, each naming its first segment in rising order; titles are trimmed, never empty and at most 512 bytes.
fn book(p:&Value,segments:usize)->Result<(Value,Value)>{let title=|v:&Value|v.as_str().map(str::trim).filter(|t|(1..=512).contains(&t.len())).map(|t|json!(t)).ok_or_else(||"INVALID_CHAPTERS".to_string());let mut chapters=Vec::new();let mut next=0;if !p["chapters"].is_null(){for c in p["chapters"].as_array().filter(|a|a.len()<=1000).ok_or("INVALID_CHAPTERS")?{let index=c["index"].as_u64().filter(|i|(next..segments as u64).contains(i)).ok_or("INVALID_CHAPTERS")?;next=index+1;chapters.push(json!({"index":index,"title":title(&c["title"])?}));}}Ok((if p["title"].is_null(){Value::Null}else{title(&p["title"])?},json!(chapters)))}
/// Whether libsndfile, which both workers read a voice sample with, knows this kind of file. The first bytes say so, not the name: an M4A renamed to .mp3 is still one.
fn sndfile_reads(path:&Path)->bool{
 use std::io::{Read,Seek,SeekFrom};let mut b=[0u8;12];let Ok(mut f)=fs::File::open(path) else{return false};if f.read_exact(&mut b).is_err(){return false}
 let aac=|b:&[u8]|b[0]==0xFF&&b[1]&0xE6==0xE0; // layer 0, which no MP3 has
 match &b[..4]{b"RIFF"|b"RF64"=>&b[8..]==b"WAVE",b"FORM"=>b[8..11]==*b"AIF",b"fLaC"|b"OggS"=>true,
  // The tag before the sound says its own length, seven bits to a byte.
  _ if b.starts_with(b"ID3")=>{let tag=b[6..10].iter().fold(0u64,|n,x|n<<7|u64::from(x&0x7F))+if b[5]&0x10!=0{20}else{10};let mut s=[0u8;2];f.seek(SeekFrom::Start(tag)).and_then(|_|f.read_exact(&mut s)).is_err()||!aac(&s)}
  _=>b[0]==0xFF&&b[1]&0xE0==0xE0&&!aac(&b)}
}
/// The containers FFmpeg may take a sample for. Not among them: playlists (hls, dash, concat), which are read as directions to other files.
const SAMPLE_FORMATS:&str="wav,w64,aiff,caf,flac,ogg,mp3,aac,loas,ac3,amr,asf,mov,matroska,avi,flv,mpeg,mpegts";
/// A voice sample as a file the workers can read: itself, or the WAV made of its sound once (M4A, AAC, WMA and videos) and kept in `samples` for the next reading.
fn sample_path(s:&Store,id:&str,ffmpeg:Option<&Path>)->Result<Value>{
 let a=s.asset(id)?;let src=PathBuf::from(required(&a,"path")?);
 if !src.is_file()||sndfile_reads(&src){return Ok(a["path"].clone())}
 let dir=s.root.join("samples");let wav=dir.join(src.file_stem().unwrap_or_default()).with_extension("wav");if wav.is_file(){return Ok(json!(wav))}
 let failed=||Err("SAMPLE_NOT_MADE: the sound of a voice sample could not be written".to_string());let Some(ffmpeg)=ffmpeg else{return failed()};
 fs::create_dir_all(&dir).map_err(|e|e.to_string())?;let part=dir.join(format!("{}.part",uuid::Uuid::new_v4()));
 let run=|to:&[&std::ffi::OsStr]|{let mut c=Command::new(ffmpeg);#[cfg(windows)] c.creation_flags(0x08000000);
 // A voice is made of 8 s: ten minutes are plenty to choose them from, and a whole film would fill the disk.
 // `file` alone: a playlist under a sample's name must not make FFmpeg fetch what it names.
 c.args(["-nostdin","-v","error","-protocol_whitelist","file","-format_whitelist",SAMPLE_FORMATS,"-i"]).arg(&src).args(["-map","0:a:0","-t","600"]).args(to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()};
 let done=run(&["-c:a".as_ref(),"pcm_s16le".as_ref(),"-f".as_ref(),"wav".as_ref(),part.as_os_str()]);
 // Another reading may have made the same file meanwhile and have it open: then this copy goes.
 let made=done.is_ok_and(|c|c.success())&&part.is_file()&&(fs::rename(&part,&wav).is_ok()||wav.is_file());let _=fs::remove_file(&part);
 if s.remove_if_gone(id,src.clone(),wav.clone())?{return Err("ASSET_NOT_FOUND".into())}
 if made{return Ok(json!(wav))}
 // Whose fault it is says a second run that writes nothing: only a recording that fails there as well is unreadable. A program that Windows
 // could not start or that crashed (an NTSTATUS, 0xC…) says nothing of the recording.
 if run(&["-f".as_ref(),"null".as_ref(),"-".as_ref()]).is_ok_and(|c|!c.success()&&!c.code().is_some_and(|c|c as u32>>28==0xC)){Err("SAMPLE_UNREADABLE: no sound could be read from the voice sample".into())}else{failed()}
}
/// The same for the worker that looks at each recording of a voice: one without a sound goes as it is, and is named as the one it cannot read.
fn path_to_hear(s:&Store,id:&str,ffmpeg:Option<&Path>)->Result<Value>{sample_path(s,id,ffmpeg).or_else(|e|if e.starts_with("SAMPLE_UNREADABLE"){Ok(s.asset(id)?["path"].clone())}else{Err(e)})}
/// Puts the author and the cover of an M4B on its payload, each only when the book has one.
fn credits(s:&Store,p:&Value,payload:&mut Value)->Result<()>{
 if !p["author"].is_null(){payload["author"]=json!(p["author"].as_str().filter(|a|a.len()<=crate::cover::MAX_AUTHOR).and_then(crate::cover::author).ok_or("INVALID_AUTHOR")?);}
 if !p["cover_asset_id"].is_null(){let path=p["cover_asset_id"].as_str().and_then(|id|s.asset(id).ok()).and_then(|a|a["path"].as_str().map(PathBuf::from)).filter(|p|p.extension().is_some_and(|e|e=="jpg")&&p.is_file()).ok_or("INVALID_COVER")?;payload["cover_path"]=json!(path);}
 Ok(())
}
pub fn prepare_request(s:&Store,j:&Value,ffmpeg:Option<&Path>)->Result<Value>{
 let kind=required(j,"kind")?;let p=&j["payload"];let id=required(j,"id")?;
 let (op,payload)=match kind.as_str(){
  "tts"=>{let text=required(p,"text")?;if text.len()>100_000{return Err("TEXT_TOO_LONG: Chia văn bản thành các đoạn nhỏ.".into())}let mut voice_id=p["voice_id"].as_str().map(str::to_string);let mut reference=p["reference_asset_id"].as_str().map(str::to_string);let (mut made,mut state)=(None,None);
   if let Some(id)=&voice_id {if let Some(v)=s.list_voices()?.iter().find(|v|v["id"]==id.as_str()){if v["kind"]=="reference"{if v["consent"]!=true{return Err("VOICE_CONSENT_REQUIRED".into())}reference=v["reference_asset_id"].as_str().map(str::to_string);made=crate::fitted::file(&s.root.join("samples"),&model_path(s,"vieneu-v3")?,v);state=crate::fitted::state(v,made.is_some());voice_id=None;}else{voice_id=v["engine_voice_id"].as_str().map(str::to_string);}}}
   let speed=p["speed"].as_f64().unwrap_or(1.0);if !(0.5..=2.0).contains(&speed){return Err("INVALID_SPEED".into())}
   let voice_cache=made.or_else(||reference.as_ref().map(|id|s.root.join("samples").join(crate::store::enrolled_name(id))));
   let reference_path=reference.map(|id|sample_path(s,&id,ffmpeg)).transpose()?;
   let mut payload=json!({"text":text,"voice_id":voice_id,"reference_path":reference_path,"voice_cache":voice_cache,"model_path":model_path(s,"vieneu-v3")?,"check_model_path":if p["check"]==true{Some(model_path(s,"whisper-small")?)}else{None},"speed":speed,"ffmpeg_path":ffmpeg.map(|p|p.to_string_lossy()),"output_name":format!("{id}.wav")});
   if state.is_some(){payload["voice_state"]=json!(state);} // not for the worker: it goes into the result
   // Without the models that compare readings the worker reads as without `careful`, and says so.
   if p["careful"]==true{payload["careful"]=json!(true);payload["listen_model_path"]=json!(Some(model_path(s,"reading-check")?).filter(|d|d.join("installed.json").is_file()));}
   ("tts",payload)},
  "stt"=>{let a=s.asset(&required(p,"asset_id")?)?;let mid=required(p,"model_id")?;if !["whisper-small","whisper-turbo"].contains(&mid.as_str()){return Err("INVALID_MODEL".into())}let lang=p["language"].as_str().unwrap_or("vi");let count=|k:&str|->Result<Option<u64>>{match &p[k]{Value::Null=>Ok(None),v=>match v.as_u64(){Some(n@1..=8)=>Ok(Some(n)),_=>Err("INVALID_SPEAKERS".into())}}};let(speakers,lo,hi)=(count("num_speakers")?,count("min_speakers")?,count("max_speakers")?);if lo.zip(hi).is_some_and(|(a,b)|a>b)||(speakers.is_some()&&(lo.is_some()||hi.is_some())){return Err("INVALID_SPEAKERS".into())}if !["vi","auto"].contains(&lang){return Err("INVALID_LANGUAGE".into())}("stt",json!({"input_path":a["path"],"model_path":model_path(s,&mid)?,"language":lang,"hear_model_path":if p["hear"]==true{Some(model_path(s,"zipformer-vi")?)}else{None},"diarize_model_path":if p["diarize"]==true{Some(model_path(s,"diarization")?)}else{None},"num_speakers":if p["diarize"]==true{speakers}else{None},"min_speakers":if p["diarize"]==true{lo}else{None},"max_speakers":if p["diarize"]==true{hi}else{None}}))},
  "separate"=>{let a=s.asset(&required(p,"asset_id")?)?;("separate",json!({"input_path":a["path"],"model_path":model_path(s,"htdemucs")?,"ffmpeg_path":ffmpeg.map(|p|p.to_string_lossy()),"output_name":format!("{id}.flac")}))},
  "model_download"=>{let mid=required(p,"model_id")?;model_path(s,&mid)?;("download",json!({"model_id":mid,"license_accepted_at":p["license_accepted_at"].as_str()}))},
  "clone_preview"=>{("clone_preview",json!({"reference_path":sample_path(s,&required(p,"asset_id")?,ffmpeg)?,"model_path":model_path(s,"vieneu-v3")?,"output_name":format!("{id}.wav")}))},
  "voice_fit"=>{let vid=required(p,"voice_id")?;let v=s.list_voices()?.into_iter().find(|v|v["id"]==vid.as_str()&&v["kind"]=="reference").ok_or("VOICE_NOT_FOUND")?;if v["consent"]!=true{return Err("VOICE_CONSENT_REQUIRED".into())}
   // A recording that cannot be read is left out by the worker, and named.
   let all=crate::store::recordings(&v).iter().map(|a|path_to_hear(s,a,ffmpeg).map(|p|json!({"id":a,"path":p}))).collect::<Result<Vec<_>>>()?;
   ("voice_fit",json!({"recordings":all,"model_path":model_path(s,"vieneu-v3")?,"output_name":format!("{id}.voice")}))},
  "render"=>{let segs=p["segments"].as_array().ok_or("INVALID_SEGMENTS")?;if segs.is_empty(){return Err("EMPTY_RENDER".into())}let timeline=p["timeline"]==true;let ms=|v:&Value|v.as_f64().filter(|x|x.is_finite()&&(0.0..=86_400_000.0).contains(x)).ok_or_else(||"INVALID_TIMELINE".to_string());let mut clips=Vec::new();for seg in segs{let tid=required(seg,"selected_take_id")?;let take=seg["takes"].as_array().and_then(|ts|ts.iter().find(|t|t["id"]==tid)).ok_or("TAKE_NOT_FOUND")?;let asset=s.asset(&required(take,"asset_id")?)?;clips.push(json!({"path":asset["path"],"trim_start_ms":seg["trim_start_ms"].as_f64().unwrap_or(0.0),"trim_end_ms":seg["trim_end_ms"],"gap_ms":seg["gap_ms"].as_f64().unwrap_or(0.0),"fade_in_ms":end_fade(&seg["fade_in_ms"],seg["trim_start_ms"].as_f64().unwrap_or(0.0)>0.0),"fade_out_ms":end_fade(&seg["fade_out_ms"],!seg["trim_end_ms"].is_null()),"gain_db":seg["gain_db"].as_f64().unwrap_or(0.0)}));if timeline{let clip=clips.last_mut().unwrap();clip["at_ms"]=json!(ms(&seg["dub_at_ms"])?);clip["rate"]=json!(seg["dub_rate"].as_f64().filter(|r|(1.0..=2.0).contains(r)).ok_or("INVALID_TIMELINE")?);/* a take read at another speed fits its cue from the reading before the speed change; an older take without it is stretched again */if let (Some(raw),Some(speed))=(take["raw_asset_id"].as_str(),take["speed"].as_f64().filter(|v|(0.5..=2.0).contains(v))){if let Some(r)=s.asset(raw).ok().filter(|r|r["path"].as_str().is_some_and(|p|Path::new(p).is_file())){clip["raw_path"]=r["path"].clone();clip["speed"]=json!(speed);}}}}let format=p["format"].as_str().unwrap_or("wav");if !["wav","mp3","m4a","flac","opus","m4b","mp4"].contains(&format)||(format=="m4b"&&timeline){return Err("INVALID_FORMAT".into())}let mut payload=json!({"clips":clips,"normalize":p["normalize"].as_bool().unwrap_or(false),"format":format,"ffmpeg_path":ffmpeg.map(|p|p.to_string_lossy()),"timeline":timeline,"pad_to_ms":if timeline{Some(ms(&p["pad_to_ms"])?)}else{None},"background_path":match &p["background_asset_id"]{Value::Null=>Value::Null,v=>s.asset(v.as_str().filter(|_|timeline).ok_or("INVALID_BACKGROUND")?).map_err(|_|"INVALID_BACKGROUND")?["path"].clone()}});if ["m4b","mp4"].contains(&format){(payload["title"],payload["chapters"])=book(p,segs.len())?;}if format=="m4b"{credits(s,p,&mut payload)?;}if format=="mp4"{payload["video"]=match &p["video"]{Value::Null=>json!("9:16"),v if ["9:16","16:9","1:1"].iter().any(|s|v==s)=>v.clone(),_=>return Err("INVALID_FORMAT".into())};for (clip,seg) in payload["clips"].as_array_mut().unwrap().iter_mut().zip(segs){spoken(clip,seg);}}("render",payload)},
  _=>return Err("INVALID_JOB_KIND".into())
 };
 Ok(json!({"protocol":1,"id":id,"operation":op,"payload":payload,"output_dir":s.root.join("jobs").join(id),"models_dir":s.models}))
}
pub fn transcript_rows(segments:&[Value])->Result<Vec<Value>>{let mut transcript=Vec::new();for seg in segments{let start=seg["start"].as_f64().ok_or("INVALID_TIMESTAMP")?;let end=seg["end"].as_f64().ok_or("INVALID_TIMESTAMP")?;if start<0.0||end<=start{return Err("INVALID_TIMESTAMP".into())}transcript.push(json!({"id":uuid::Uuid::new_v4().to_string(),"start_ms":(start*1000.0).round(),"end_ms":(end*1000.0).round(),"text":seg["text"],"speaker":seg["speaker"].as_u64(),"overlap_speaker":seg["overlap"].as_u64()}));if let Some(d)=seg["doubt"].as_array(){transcript.last_mut().unwrap()["doubt"]=json!(d);}}Ok(transcript)}
/// After a separation, a render, a transcription or the making of a voice ends in any state its job folder keeps only worker.log: the output was taken in, and what is left is a cancelled or failed partial, or the recording a killed worker had given to its child process.
pub fn remove_partials(dir:&Path){
 // What a killed worker had started may hold its files for a moment longer.
 for _ in 0..40{let mut left=false;for e in fs::read_dir(dir).into_iter().flatten().flatten(){if e.file_name()!="worker.log"{let p=e.path();left|=if e.file_type().is_ok_and(|t|t.is_dir()){fs::remove_dir_all(p)}else{fs::remove_file(p)}.is_err();}}if !left{break}thread::sleep(Duration::from_millis(50));}
}
/// The kinds of job that is done for.
pub fn leaves_partials(kind:&Value)->bool{kind=="separate"||kind=="render"||kind=="voice_fit"||kind=="stt"}
/// Versions up to 1.0.31 left a second copy of every take and export in `jobs/<id>/`. Deletes a file there only when its exact bytes are an asset (assets are named by their SHA-256, checked again here).
pub fn remove_imported_copies(root:&Path){
 // What a reading left behind when the app was killed in the middle of it.
 for dir in fs::read_dir(root.join("jobs")).into_iter().flatten().flatten(){if dir.file_name().to_string_lossy().starts_with(READING){let _=fs::remove_dir_all(dir.path());}}
 let sha=|p:&Path|{let mut h=Sha256::new();fs::File::open(p).and_then(|mut f|std::io::copy(&mut f,&mut h)).ok().map(|_|format!("{:x}",h.finalize()))};
 for dir in fs::read_dir(root.join("jobs")).into_iter().flatten().flatten().filter(|d|d.file_type().is_ok_and(|t|t.is_dir())){for e in fs::read_dir(dir.path()).into_iter().flatten().flatten(){
  let p=e.path();let Some(ext)=p.extension().and_then(|x|x.to_str()).filter(|x|*x!="log") else{continue};if !e.file_type().is_ok_and(|t|t.is_file()){continue}
  let Some(hash)=sha(&p) else{continue};
  if sha(&root.join("assets").join(format!("{hash}.{}",ext.to_lowercase()))).as_ref()==Some(&hash){let _=fs::remove_file(&p);}
 }}
}
/// A day: longer than any transcription that may still use its folder.
const HEARING_AGE:Duration=Duration::from_secs(86_400);
/// Up to 2.7.0 a killed worker left the recording it was listening to in the temp folder, as `vang-diarize-<id>`. Deletes those `older` than that: only folders with such a
/// name that hold nothing but the files the workers write there. A folder in use goes on: its open file cannot be deleted. The same for the few seconds of
/// a voice's recording (`clone-trim-<id>.wav`) that a worker killed while it read them leaves there.
pub fn remove_old_hearings(temp:&Path,older:Duration){
 let ours=|n:&str|n.strip_prefix("vang-diarize-").is_some_and(|id|(id.len()==32&&id.bytes().all(|b|b.is_ascii_hexdigit()))||(id.len()==8&&id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')));
 let old=|m:&fs::Metadata|m.modified().ok().and_then(|t|t.elapsed().ok()).is_some_and(|a|a>=older);
 for dir in fs::read_dir(temp).into_iter().flatten().flatten().filter(|d|ours(&d.file_name().to_string_lossy())&&d.metadata().is_ok_and(|m|m.is_dir()&&old(&m))){
  let Ok(files)=fs::read_dir(dir.path()).and_then(|r|r.collect::<std::io::Result<Vec<_>>>()) else{continue};
  if files.iter().all(|f|["audio.npy","turns.json","words.json","pieces.json"].iter().any(|n|f.file_name()==*n)&&f.metadata().is_ok_and(|m|m.is_file()&&old(&m))){let _=fs::remove_dir_all(dir.path());}
 }
 let crop=|n:&str|n.strip_prefix("clone-trim-").and_then(|n|n.strip_suffix(".wav")).is_some_and(|id|uuid::Uuid::parse_str(id).is_ok()||(id.len()==8&&id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')));
 for f in fs::read_dir(temp).into_iter().flatten().flatten().filter(|f|crop(&f.file_name().to_string_lossy())&&f.metadata().is_ok_and(|m|m.is_file()&&old(&m))){let _=fs::remove_file(f.path());}
}
pub fn validate_output(output_dir:&Path,path:&Path)->Result<PathBuf>{let root=output_dir.canonicalize().map_err(|e|e.to_string())?;let file=path.canonicalize().map_err(|e|e.to_string())?;if !file.starts_with(root)||!file.is_file(){return Err("INVALID_OUTPUT: Worker returned a path outside its job directory".into())}Ok(file)}
impl Runtime{
 pub fn new(resource:PathBuf,source:PathBuf)->Self{Self{resource,source,shutdown:AtomicBool::new(false),matching:AtomicUsize::new(0),rust_ops:engine::RUST_OPS,reader:Mutex::new(None),busy:Arc::default(),ending:AtomicBool::new(false),keep:AtomicU64::new(0),small:total_memory_mb().as_u64().is_some_and(|m|m<ROOMY),heard:Mutex::default(),queue:OnceLock::new()}}
 /// Routes these operations to the native worker instead of the release's `RUST_OPS` (tests, and the gate's A/B runs).
 pub fn with_rust_ops(mut self,ops:&'static [&'static str])->Self{self.rust_ops=ops;self}
 /// As on a computer with that little memory, or not (tests).
 pub fn with_small_memory(mut self,small:bool)->Self{self.small=small;self}
 pub fn worker(&self)->PathBuf{let p=self.resource.join("worker/main.py");if p.exists()||!cfg!(debug_assertions){p}else{self.source.join("worker/main.py")}}
 pub fn python(&self)->Option<PathBuf>{self.resolve("VANG_PYTHON",&["runtime/python/python.exe","runtime/python.exe","runtime/.venv/Scripts/python.exe",".venv/Scripts/python.exe"])}
 pub fn native_worker(&self)->Option<PathBuf>{self.resolve("VANG_NATIVE_WORKER",&["worker/vang-worker.exe"])}
 pub fn ffmpeg(&self)->Option<PathBuf>{self.resolve("VANG_FFMPEG",&["runtime/ffmpeg/ffmpeg.exe","runtime/ffmpeg.exe"])}
 fn resolve(&self,env:&str,rels:&[&str])->Option<PathBuf>{// Release builds never look at the source checkout or developer env vars.
  let roots:&[&PathBuf]=if cfg!(debug_assertions){&[&self.resource,&self.source]}else{&[&self.resource]};for root in roots{for rel in rels{let p=root.join(rel);if p.is_file(){return Some(p)}}}if cfg!(debug_assertions){if let Some(p)=std::env::var_os(env).map(PathBuf::from).filter(|p|p.is_file()){return Some(p)}}None}
 pub fn status(&self)->Value{let p=self.python();let f=self.ffmpeg();let w=self.worker().is_file();let n=self.native_worker();json!({"python_ready":p.is_some(),"ffmpeg_ready":f.is_some(),"worker_ready":w,"native_worker_ready":n.is_some(),"python_path":p,"ffmpeg_path":f,"native_worker_path":n,"total_memory_mb":total_memory_mb(),"message":if !w{"Thiếu worker. Kiểm tra bộ cài."}else if p.is_none(){"Chưa có runtime Python riêng. Chạy scripts/setup-runtime.ps1 khi phát triển, hoặc cài gói runtime đầy đủ."}else if f.is_none(){"Thiếu FFmpeg riêng để xuất audio. TTS/STT có thể dùng sau khi tải model."}else{"Runtime đã tìm thấy. Cần tải model trước lần sử dụng đầu tiên."}})}
 pub fn start(self:Arc<Self>,store:Arc<Store>){thread::spawn(move||{let _=self.queue.set(thread::current());remove_imported_copies(&store.root);remove_old_hearings(&std::env::temp_dir(),HEARING_AGE);let _=store.sweep_samples();let _=store.make_due();while !self.shutdown.load(Ordering::Relaxed){match self.run_next(&store){Ok(true)=>{},Ok(false)=>thread::park_timeout(Duration::from_millis(300)),Err(_)=>thread::sleep(Duration::from_secs(1))}}});}
 /// Has a job that was just put into the queue begin at once.
 pub fn wake(&self){if let Some(t)=self.queue.get(){t.unpark();}}
 /// Runs the next waiting job to its end, TTS jobs up to `TTS_BATCH` at once; false when none waits. A take whose readings are compared
 /// takes minutes, so it runs alone: it can be called off, and others need not wait for more than one.
 pub fn run_next(&self,store:&Store)->Result<bool>{
  let compared=self.compares(store);store.compared.store(compared,Ordering::Relaxed);let Some(j)=store.claim_next()? else{return Ok(false)};let mut jobs=vec![j];if jobs[0]["kind"]=="tts"&&!(compared&&jobs[0]["payload"]["careful"]==true)&&!self.one_by_one(store,&jobs[0]){jobs.extend(store.claim_queued("tts",TTS_BATCH-1,!compared).unwrap_or_default());}
  if let Err(e)=self.execute(store,&jobs){if !self.shutdown.load(Ordering::Relaxed){for j in &jobs{let _=store.fail(j["id"].as_str().unwrap_or(""),&e);}}}
  if let (true,Some(id))=(leaves_partials(&jobs[0]["kind"]),jobs[0]["id"].as_str()){remove_partials(&store.root.join("jobs").join(id));}
  Ok(true)
 }
 /// Whether a careful reading has its readings compared here: the native worker reads, and the models for it are there.
 fn compares(&self,s:&Store)->bool{s.models.join("reading-check").join("installed.json").is_file()&&self.engine_for(s,&json!({"operation":"tts","payload":{}}))==Engine::Rust}
 /// Whether takes go to the kept reader one after another: it has the model already, and then one that is called off goes at once.
 fn one_by_one(&self,s:&Store,j:&Value)->bool{j["payload"]["check"]!=true&&self.engine_for(s,&json!({"operation":"tts","payload":{}}))==Engine::Rust&&self.reader.lock().unwrap().as_mut().is_some_and(|w|matches!(w.child.try_wait(),Ok(None)))}
 /// Gives `send` the sound of a take while it is made: what there is of it, then each further bit, and an empty one when the take is in
 /// the store. False when the job neither waits nor runs. A take that has to begin again on Python is not heard on. One listener at a time.
 pub fn hear(&self,s:&Store,job:&str,mut send:Hear)->Result<bool>{
  let mut h=self.heard.lock().unwrap();if !["queued","running"].contains(&s.job(job)?["status"].as_str().unwrap_or("")){return Ok(false)}
  if h.job==job{for b in &h.bits{send(b.clone());}}h.to=Some((job.into(),send));Ok(true)
 }
 fn heard(&self,job:&str,wav:Vec<u8>){let mut h=self.heard.lock().unwrap();if h.job!=job{h.job=job.into();h.bits.clear();}if let Some((_,send))=h.to.as_mut().filter(|t|t.0==job){send(wav.clone());}h.bits.push(wav);}
 /// The take of `job` is in the store, or (`made` false) it is given up.
 fn heard_out(&self,job:&str,made:bool){let mut h=self.heard.lock().unwrap();if h.job==job{h.job.clear();h.bits.clear();}if let Some((_,mut send))=h.to.take_if(|t|t.0==job){if made{send(Vec::new());}}}
 /// Runs claimed jobs (one job, or a batch of TTS jobs).
 pub fn execute(&self,s:&Store,jobs:&[Value])->Result<()> {
  // A kept reader has the files of the voice pack open: none may stay or come while that is installed anew.
  let pack=jobs[0]["kind"]=="model_download"&&jobs[0]["payload"]["model_id"]=="vieneu-v3";
  // Nor is there room for one beside a comparison of readings on a small computer; a reading meanwhile loads the voice for itself.
  let careful=self.small&&jobs[0]["kind"]=="tts"&&jobs[0]["payload"]["careful"]==true&&self.compares(s);let keep=if pack||careful{let k=self.keep.swap(0,Ordering::Relaxed);self.let_go();k}else{0};
  let done=self.run(s,jobs);
  for j in jobs{self.heard_out(j["id"].as_str().unwrap_or(""),false);} // failed or cancelled: a retry has the same id and begins anew
  if keep>0{let _=self.keep.compare_exchange(0,keep,Ordering::Relaxed,Ordering::Relaxed);}if pack&&done.is_ok()||careful&&keep==u64::MAX&&s.waiting("tts",true).is_ok_and(|n|n==0){self.warm(s);}
  done
 }
 /// On the worker their operation routes to; what a failing native worker could not finish is rerun on Python, once.
 fn run(&self,s:&Store,jobs:&[Value])->Result<()> {
  let _awake=Awake::hold();let j=&jobs[0];let id=required(j,"id")?;
  let is_tts=j["kind"]=="tts";let mut ids:Vec<String>=Vec::new();
  // A batch runs under the request of its first usable job: one that cannot be prepared, the first included, fails alone.
  let request=if is_tts{let (mut items,mut first)=(Vec::new(),None);for job in jobs{let jid=required(job,"id")?;match prepare_request(s,job,self.ffmpeg().as_deref()){Ok(r)=>{let mut item=r["payload"].clone();item["output_name"]=json!(format!("{jid}.wav"));items.push(item);ids.push(jid);first.get_or_insert(r);},Err(e)=>{let _=s.fail(&jid,&e);}}}let Some(mut r)=first else{return Ok(())};r["payload"]=json!({"model_path":items[0]["model_path"].clone(),"items":items});r}else{prepare_request(s,j,self.ffmpeg().as_deref())?};
  let out=PathBuf::from(request["output_dir"].as_str().ok_or("INVALID_OUTPUT")?);let _=fs::remove_dir_all(&out);fs::create_dir_all(&out).map_err(|e|e.to_string())?;
  let op=request["operation"].as_str().unwrap_or("").to_string();let engine=self.engine_for(s,&request);let mut request=request;
  if is_tts&&ids.len()==1&&engine==Engine::Rust&&self.keep.load(Ordering::Relaxed)>0&&request["payload"]["items"][0]["listen_model_path"].is_null()&&s.waiting("tts",!self.compares(s))?<=AHEAD{request["payload"]["items"][0]["aloud"]=json!("take");}
  let mut run=self.attempt(s,engine,false,&request,&out,&ids)?;
  let Some((code,exit))=(engine==Engine::Rust).then(||fallback_reason(&run,&request,is_tts)).flatten() else{
   if engine==Engine::Rust{if let (Some(code),true)=(run.exit,run.result.is_some()){if code!=0{engine::log_fallback(&s.root,&op,"EXIT_AFTER_RESULT",Some(code),"exit_after_result",request["payload"]["reference_path"].is_string());}}}
   return self.conclude(s,j,&id,&out,engine,false,is_tts,&ids,run);
  };
  for id in &ids{self.heard_out(id,false);}
  // Rerun once, with only what the native worker did not finish: its job folder is emptied (finished outputs were already imported).
  engine::log_fallback(&s.root,&op,&code,exit,"rerun",request["payload"]["reference_path"].is_string()||request["payload"]["items"].as_array().is_some_and(|a|a.iter().any(|i|i["reference_path"].is_string())));
  for e in fs::read_dir(&out).into_iter().flatten().flatten(){if e.file_name()!="worker.log"{let p=e.path();let _=if p.is_dir(){fs::remove_dir_all(p)}else{fs::remove_file(p)};}}
  if let Ok(mut log)=fs::OpenOptions::new().append(true).open(out.join("worker.log")){let _=writeln!(log,"\n--- {code} (exit {exit:?}): rerun on Python ---");}
  let mut again=request.clone();let mut sub_ids=ids.clone();
  if is_tts{let mut left:Vec<usize>=run.pending.iter().copied().collect();left.sort();sub_ids=left.iter().map(|&i|ids[i].clone()).collect();let items=request["payload"]["items"].as_array().cloned().unwrap_or_default();again["payload"]["items"]=json!(left.iter().map(|&i|items[i].clone()).collect::<Vec<_>>());}
  run=match self.attempt(s,Engine::Python,true,&again,&out,&sub_ids){Ok(r)=>r,Err(e) if is_tts&&e!="CANCELLED"=>{for i in &run.pending{let _=s.fail(&ids[*i],&e);}return Ok(())},Err(e)=>return Err(e)};
  self.conclude(s,j,&id,&out,Engine::Python,true,is_tts,&sub_ids,run)
 }
 /// The end of a job: a TTS batch fails the items nobody reported; any other job imports its output and finishes.
 #[allow(clippy::too_many_arguments)]
 fn conclude(&self,s:&Store,j:&Value,id:&str,out:&Path,engine:Engine,fell_back:bool,is_tts:bool,ids:&[String],run:Attempt)->Result<()>{
  if is_tts{let reason=run.failure.unwrap_or_else(||"WORKER_PROTOCOL: No result for this segment".into());for i in run.pending{let _=s.fail(&ids[i],&reason);}return Ok(())}
  if let Some(e)=run.failure{return Err(e)}let mut result=run.result.ok_or("WORKER_PROTOCOL: No completed result")?;
  result["engine"]=json!(engine.name());result["fallback"]=json!(fell_back);
  if ["tts","render","clone_preview","separate"].contains(&j["kind"].as_str().unwrap_or("")){import_output(s,out,&mut result)?;}
  if j["kind"]=="stt"{result["transcript"]=json!(transcript_rows(result["segments"].as_array().ok_or("INVALID_TRANSCRIPT_RESULT")?)?);}
  if j["kind"]=="voice_fit"{if s.job(id)?["status"]!="running"{return Err("CANCELLED".into())}let path=validate_output(out,Path::new(&required(&result,"path")?))?;s.set_fitted(&required(&j["payload"],"voice_id")?,crate::fitted::record(&path,&result["recordings"])?)?;
   // The voice has it all now; a finished job that named the recordings would keep them from being deleted with their voice.
   if let Some(o)=result.as_object_mut(){o.remove("path");o.remove("recordings");}}
  s.finish(id,result)?;if j["kind"]=="model_download"&&j["payload"]["model_id"]=="vieneu-v3"{let _=s.make_due();}Ok(())
 }
 /// The engine an operation runs on: the native worker when the release routes it there, it can run this request, it is installed and the
 /// user has not chosen Python.
 fn engine_for(&self,s:&Store,request:&Value)->Engine{
  let op=request["operation"].as_str().unwrap_or("");
  let user_python=s.settings().is_ok_and(|x|x["worker_engines"][op]=="python");
  // The separation pack is a Python runtime only the Python worker knows how to fetch and verify.
  let pack=op=="download"&&request["payload"]["model_id"]=="separation-runtime";
  if engine::native_only(request){return Engine::Rust}
  if self.rust_ops.contains(&op)&&!user_python&&!pack&&engine::native_can_run(request)&&self.native_worker().is_some(){Engine::Rust}else{Engine::Python}
 }
 /// One worker process for one request: its events are applied to the queue as they arrive; the outcome says how it ended.
 fn attempt(&self,s:&Store,engine:Engine,fell_back:bool,request:&Value,out:&Path,ids:&[String])->Result<Attempt>{
  let id=request["id"].as_str().ok_or("INVALID_REQUEST")?.to_string();let is_tts=!ids.is_empty();
  let mut run=Attempt{since:Some(Instant::now()),pending:(0..ids.len()).collect(),..Attempt::default()};
  // The kept reader stays free for reading aloud while the readings of a take are compared.
  let one=ids.len()==1&&["check_model_path","listen_model_path"].iter().all(|k|request["payload"]["items"][0][k].is_null());let mut line=None;
  let mut w=self.worker_for(s,engine,request,out,one)?;
  loop{
   let all_cancelled=if is_tts{run.pending.iter().all(|&i|s.job(&ids[i]).map(|x|x["status"]=="cancelled").unwrap_or(true))}else{s.job(&id)?["status"]=="cancelled"};
   if self.shutdown.load(Ordering::Relaxed)||all_cancelled{self.call_off(w,&id);
    // Every segment has its end state and the worker is only unloading: the batch is over, not cancelled.
    return if is_tts&&run.pending.is_empty(){Ok(run)}else{Err("CANCELLED".into())}}
   if request["operation"]=="voice_fit"&&s.give_way(&id)?{self.call_off(w,&id);return Err("GAVE_WAY".into())} // queued again: there is nothing to fail
   while let Some(line)=line.take().or_else(||w.lines.try_recv().ok()){if line.len()>8_000_000{run.failure=Some("WORKER_PROTOCOL: oversized event".into());continue}if let Ok(e)=serde_json::from_str::<Value>(&line){if e["id"]!=id.as_str()||e["protocol"]!=1{continue}self.on_event(s,engine,fell_back,&mut run,&e,&id,ids,request,true)}}
   // The kept reader goes on after its last event, unless its engine failed.
   if w.kept.is_some()&&(run.result.is_some()||run.code.is_some()){if run.item_code.is_none()&&!run.code.as_deref().is_some_and(engine::eligible_code){self.give_back(w);}return Ok(run)}
   if let Some(exit)=w.child.try_wait().map_err(|e|e.to_string())?{
    if w.kept.is_some()&&exit.success(){w=self.worker_for(s,engine,request,out,false)?;continue} // it had just ended by itself
    w.job.kill(); // anything the worker started and left running dies with it, and no stray handle keeps its output open
    for line in w.lines.iter(){if let Ok(e)=serde_json::from_str::<Value>(&line){if e["id"]==id.as_str()&&e["protocol"]==1{self.on_event(s,engine,fell_back,&mut run,&e,&id,ids,request,false)}}}
    run.exit=exit.code();
    // The native worker's `result` is final whatever its exit code; Python's crash after a result still fails the job.
    if !exit.success()&&run.failure.is_none()&&(engine==Engine::Python||run.result.is_none()){let why=format!("WORKER_EXIT: {exit}. {}Xem worker.log trong thư mục job.",exit_hint(exit.code()));run.failure=Some(if w.kept.is_some(){why.replace("worker.log trong thư mục job","reader.log trong thư mục dữ liệu").replace("worker.log","reader.log")}else{why})}
    return Ok(run)}
   line=match w.lines.recv_timeout(Duration::from_millis(100)){Ok(l)=>Some(l),Err(RecvTimeoutError::Timeout)=>None,Err(_)=>{thread::sleep(Duration::from_millis(20));None}};
  }
 }
 /// A worker at work on `request`: the kept reader when `may_keep` lets it and it is free, else a process of its own.
 fn worker_for(&self,s:&Store,engine:Engine,request:&Value,out:&Path,may_keep:bool)->Result<Process>{
  let line=request.to_string();
  if may_keep&&engine==Engine::Rust{if let Some(mut w)=self.kept_reader(s){if w.tell(&line).is_ok(){return Ok(w)}}}
  let log=fs::OpenOptions::new().create(true).append(true).open(out.join("worker.log")).map_err(|e|e.to_string())?;
  let mut w=self.launch(s,engine,request["operation"]=="separate",None,log)?;w.tell(&line).map_err(|e|format!("WORKER_REQUEST: {e}"))?;w.input=None;Ok(w)
 }
 /// The kept reader, started when there is none yet; None when it may not stay or a reading that goes on has it.
 fn kept_reader(&self,s:&Store)->Option<Process>{
  let asked=Instant::now();
  loop{
   let idle=self.keep.load(Ordering::Relaxed);if idle==0{return None}
   let mut slot=self.reader.lock().unwrap();
   // One that ended by itself (idle, or memory ran short) is replaced.
   if let Some(w)=slot.take().and_then(|mut w|matches!(w.child.try_wait(),Ok(None)).then_some(w)){self.busy.store(true,Ordering::SeqCst);return Some(w)}
   let none=!self.busy.swap(true,Ordering::SeqCst);drop(slot);
   if none{
    let log=fs::File::create(s.root.join("reader.log"));
    return log.map_err(|e|e.to_string()).and_then(|log|self.launch(s,Engine::Rust,false,Some(idle),log)).map_err(|_|self.busy.store(false,Ordering::SeqCst)).ok()}
   // A reading that the new one ends needs a moment to see it.
   if !self.ending.load(Ordering::SeqCst)&&asked.elapsed()>Duration::from_millis(200){return None}
   thread::sleep(Duration::from_millis(5));
  }
 }
 fn give_back(&self,w:Process){
  let mut slot=self.reader.lock().unwrap();
  if slot.is_none()&&!self.shutdown.load(Ordering::Relaxed)&&w.kept.as_ref().is_some_and(|k|k.0==self.keep.load(Ordering::Relaxed)){self.busy.store(false,Ordering::SeqCst);*slot=Some(w);}
 }
 /// Ends a request before its answer. The kept reader only breaks off the reading, and says so before the folder of the reading goes.
 fn call_off(&self,mut w:Process,id:&str){
  if w.kept.is_none()||self.shutdown.load(Ordering::Relaxed){return}
  // One that was just started loads the voice before it sees the cancel; that is over sooner than another start.
  self.ending.store(true,Ordering::SeqCst);let until=(Instant::now()+Duration::from_secs(3)).max(w.since+Duration::from_secs(8));
  let ended=w.tell("cancel").is_ok()&&loop{match w.lines.recv_timeout(until.saturating_duration_since(Instant::now())){
   Ok(l)=>if serde_json::from_str::<Value>(&l).is_ok_and(|e|e["id"]==id&&is_last(&e)){break true},Err(_)=>break false}};
  if ended{self.give_back(w);}else{drop(w);}self.ending.store(false,Ordering::SeqCst);
 }
 /// How long the kept reader may stay without a reading, in seconds: `u64::MAX` is as long as Vang runs, 0 keeps none.
 pub fn keep_reader(&self,idle:u64){if self.keep.swap(idle,Ordering::Relaxed)!=idle{self.let_go();}}
 /// Puts the choice of the user into effect; true when the voice is to be there before anybody asks for it.
 pub fn apply(&self,settings:&Value)->bool{let python=settings["worker_engines"]["tts"]=="python";let stays=!python&&reader_stays(settings);self.keep_reader(if python{0}else if stays{u64::MAX}else{SPARE});stays}
 /// Ends the kept reader while nothing is read with it; the next reading starts another.
 pub fn let_go(&self){drop(self.reader.lock().unwrap().take());}
 /// Has the kept reader load the voice before it is asked to read. Nothing happens when it has it, may not stay or cannot run here.
 pub fn warm(&self,s:&Store){
  let Ok(model)=model_path(s,"vieneu-v3") else{return};let request=json!({"protocol":1,"id":"warm","operation":"warm","payload":{"model_path":model}});
  if !model.join("installed.json").is_file()||self.engine_for(s,&json!({"operation":"tts","payload":{}}))!=Engine::Rust{return}
  if let Some(mut w)=self.kept_reader(s){if w.tell(&request.to_string()).is_ok(){self.give_back(w);}}
 }
 /// Starts one worker process, the kept reader with the idle seconds it may stay; its output lines arrive on the channel, which closes
 /// when the process ends.
 fn launch(&self,s:&Store,engine:Engine,separating:bool,idle:Option<u64>,log:fs::File)->Result<Process>{
  let mut cmd=match engine{
   Engine::Python=>{let python=if separating{crate::pack::ready_python(&s.root,&self.worker().with_file_name("models.json"))?}else{self.python().ok_or("RUNTIME_MISSING: Cài runtime Python riêng trước.")?};let mut c=Command::new(python);if separating{c.arg("-B");}c.arg("-I").arg("-X").arg("utf8").arg(self.worker()).env("PYTHONUTF8","1").env("PYTHONIOENCODING","utf-8");c},
   Engine::Rust=>Command::new(self.native_worker().ok_or("RUNTIME_MISSING: Thiếu bộ xử lý gốc.")?)};
  if let Some(idle)=idle{cmd.arg("serve").arg(idle.to_string());}
  if let Some(f)=self.ffmpeg(){cmd.env("VANG_FFMPEG",&f).env("VANG_FFPROBE",f.with_file_name("ffprobe.exe"));}cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::from(log)).env("HF_HUB_DISABLE_TELEMETRY","1");
  #[cfg(windows)] cmd.creation_flags(0x08000000);
  let mut child=cmd.spawn().map_err(|e|format!("WORKER_START: {e}"))?;
  let job=Job::new(0);job.adopt(&child);
  let (input,stdout)=(child.stdin.take(),child.stdout.take());let(tx,lines)=std::sync::mpsc::channel();let w=Process{child,job,input,lines,kept:idle.map(|i|(i,self.busy.clone())),since:Instant::now()};
  let stdout=stdout.ok_or("WORKER_STDOUT")?;thread::spawn(move||{for line in BufReader::new(stdout).lines(){match line{Ok(s)=>{if tx.send(s).is_err(){break}},Err(_)=>break}}});
  Ok(w)
 }
 /// Reads `texts` aloud without a job: `send` gets one WAV per text, in order (empty for a text without anything to say). Nothing goes into
 /// the database, and the folder with the audio is gone when it ends. What a failing native worker could not finish runs on Python, once.
 /// With `aloud`, `send` gets the sound of a text while it is made, in any number of WAVs, and an empty one after each text.
 pub fn speak(&self,s:&Store,texts:&[String],voice:Option<&str>,aloud:bool,stopped:&dyn Fn()->bool,send:&mut dyn FnMut(Vec<u8>))->Result<()>{
  if texts.is_empty(){return Ok(())}
  let model=model_path(s,"vieneu-v3")?;if !model.join("installed.json").is_file(){return Err("MODEL_MISSING".into())}
  let id=format!("{READING}{}",uuid::Uuid::new_v4());let ffmpeg=self.ffmpeg();
  let items=texts.iter().enumerate().map(|(i,t)|prepare_request(s,&json!({"kind":"tts","id":i.to_string(),"payload":{"text":t,"voice_id":voice}}),ffmpeg.as_deref()).map(|r|{let mut item=r["payload"].clone();if aloud{item["aloud"]=json!(true);}item})).collect::<Result<Vec<_>>>()?;
  let folder=Gone(s.root.join("jobs").join(&id));let out=&folder.0;fs::create_dir_all(out).map_err(|e|e.to_string())?;
  let mut request=json!({"protocol":1,"id":id,"operation":"tts","payload":{"model_path":model,"items":items},"output_dir":out,"models_dir":s.models});
  let (mut engine,mut keep)=(self.engine_for(s,&request),true);
  let (mut audio,mut next,mut said,mut refused)=(vec![None;texts.len()],0,false,None);
  let error=|e:&Value|{let code=e["code"].as_str().unwrap_or("WORKER_ERROR");(code.to_string(),format!("{code}: {}",e["message"].as_str().unwrap_or("Lỗi worker")))};
  loop{
   let todo:Vec<usize>=(0..texts.len()).filter(|&i|audio[i].is_none()).collect();request["payload"]["items"]=json!(todo.iter().map(|&i|&items[i]).collect::<Vec<_>>());
   // The worker, dropped before `folder`, is done with the folder when that is deleted.
   let mut w=self.worker_for(s,engine,&request,out,keep)?;let (mut code,mut failure,mut answered,mut heard)=(None,None,false,None);
   while !answered{
    if stopped()||self.shutdown.load(Ordering::Relaxed){self.call_off(w,&id);return Err("CANCELLED".into())}
    let line=match w.lines.recv_timeout(Duration::from_millis(20)){Ok(l)=>l,Err(RecvTimeoutError::Timeout)=>continue,Err(_)=>break};
    let Some(e)=serde_json::from_str::<Value>(&line).ok().filter(|e|e["id"]==id.as_str()&&e["protocol"]==1) else{continue};
    match e["event"].as_str(){
     Some("item")=>{let Some(&i)=e["index"].as_u64().and_then(|k|todo.get(k as usize)) else{continue};
      // A bit of a text whose turn has not come, because an earlier one runs again, is heard with the whole.
      if !e["sound"].is_null(){let a=taken(out,&e["sound"])?;if i==next{send(a);heard=Some(i);}continue}
      if e["error"].is_null(){let a=taken(out,&e["result"]["path"])?;audio[i]=Some(if heard==Some(i){Vec::new()}else{a});said=true;}
      else{let (c,text)=error(&e["error"]);if engine==Engine::Rust&&engine::eligible_code(&c){code=Some(c);}else{audio[i]=Some(Vec::new());refused=Some(text);}}
      while let Some(wav)=audio.get_mut(next).and_then(Option::as_mut){let wav=std::mem::take(wav);if aloud&&!wav.is_empty(){send(wav);send(Vec::new());}else{send(wav);}next+=1;}}
     Some("error")=>{let (c,text)=error(&e);failure=Some(text);code=Some(c);}
     _=>{}}
    answered=w.kept.is_some()&&is_last(&e);
   }
   let exit=if answered{None}else{w.child.wait().map_err(|e|e.to_string())?.code()};
   if answered{if !code.as_deref().is_some_and(engine::eligible_code){self.give_back(w);}}
   else if w.kept.is_some()&&exit==Some(0){keep=false;continue} // it had just ended by itself
   else{drop(w);}
   if next==texts.len(){break}
   if engine==Engine::Rust&&code.as_deref().map_or_else(||engine::eligible_exit(exit),engine::eligible_code){
    engine::log_fallback(&s.root,"tts",code.as_deref().unwrap_or("WORKER_EXIT"),exit,"rerun",items.iter().any(|i|i["reference_path"].is_string()));engine=Engine::Python;continue}
   return Err(failure.unwrap_or_else(||format!("WORKER_EXIT: {exit:?}. {}",exit_hint(exit))))
  }
  // A text without words among others is skipped; when nothing at all could be said, say why.
  match refused{Some(e) if !said=>Err(e),_=>Ok(())}
 }
 /// Whether the recordings of a voice are good enough and sound like one person, and the one the voice then reads from: the worker's
 /// `voice_match`, without a job. One alone is only checked, which needs no voice pack. A newer call ends an older one (CANCELLED): the form
 /// asks again with each recording. Only the native worker can, whatever engine the settings name for reading.
 pub fn match_recordings(&self,s:&Store,ids:&[String])->Result<Value>{
  let mine=self.matching.fetch_add(1,Ordering::SeqCst)+1;
  if ids.is_empty(){return Ok(Value::Null)}
  if ids.len()>crate::store::MAX_RECORDINGS{return Err("INVALID_VOICE: too many recordings".into())}
  let ffmpeg=self.ffmpeg();let paths=ids.iter().map(|id|path_to_hear(s,id,ffmpeg.as_deref())).collect::<Result<Vec<_>>>()?;
  let model=model_path(s,"vieneu-v3")?;if ids.len()>1&&!model.join("installed.json").is_file(){return Err("MODEL_MISSING".into())}
  let id=format!("{READING}{}",uuid::Uuid::new_v4());let folder=Gone(s.root.join("jobs").join(&id));fs::create_dir_all(&folder.0).map_err(|e|e.to_string())?;
  let request=json!({"protocol":1,"id":id,"operation":"voice_match","payload":{"model_path":model,"reference_paths":paths},"output_dir":folder.0,"models_dir":s.models});
  let mut w=self.worker_for(s,Engine::Rust,&request,&folder.0,false)?;let mut end=None;
  let stopped=loop{
   if self.matching.load(Ordering::SeqCst)!=mine||self.shutdown.load(Ordering::Relaxed){break true}
   match w.lines.recv_timeout(Duration::from_millis(50)){Ok(l)=>if let Some(e)=serde_json::from_str::<Value>(&l).ok().filter(|e|e["id"]==id.as_str()&&e["protocol"]==1){match e["event"].as_str(){
     Some("result")=>end=Some(Ok(e["result"].clone())),Some("error")=>end=Some(Err(format!("{}: {}",e["code"].as_str().unwrap_or("WORKER_ERROR"),e["message"].as_str().unwrap_or("Lỗi worker")))),_=>{}}},
    Err(RecvTimeoutError::Timeout)=>{},Err(_)=>break false}};
  // The worker, dropped before `folder`, is done with the folder when that is deleted.
  if stopped{return Err("CANCELLED".into())}let exit=w.child.wait().map_err(|e|e.to_string())?.code();
  end.unwrap_or_else(||Err(format!("WORKER_EXIT: {exit:?}. {}",exit_hint(exit))))
 }
 #[allow(clippy::too_many_arguments)]
 fn on_event(&self,s:&Store,engine:Engine,fell_back:bool,run:&mut Attempt,e:&Value,id:&str,ids:&[String],request:&Value,live:bool){
  match e["event"].as_str(){
   Some("item")=>self.finish_item(s,engine,fell_back,run,ids,e,request),
   Some("progress") if live=>{let target=if !ids.is_empty(){run.pending.iter().min().map(|&i|ids[i].clone())}else{Some(id.to_string())};if let Some(t)=target{let _=s.progress(&t,e["progress"].as_f64().unwrap_or(0.0));}},
   Some("result")=>run.result=Some(e["result"].clone()),
   Some("error")=>{let code=e["code"].as_str().unwrap_or("WORKER_ERROR");run.code=Some(code.to_string());run.failure=Some(format!("{}: {}",code,e["message"].as_str().unwrap_or("Lỗi worker")))},
   _=>{}}
 }
 #[allow(clippy::too_many_arguments)] fn finish_item(&self,s:&Store,engine:Engine,fell_back:bool,run:&mut Attempt,ids:&[String],e:&Value,request:&Value){
  let Some(i)=e["index"].as_u64().map(|i|i as usize).filter(|i|run.pending.contains(i)&&!run.deferred.contains(i)) else {return};
  if !e["sound"].is_null(){if let Ok(wav)=required(request,"output_dir").and_then(|out|taken(Path::new(&out),&e["sound"])){self.heard(&ids[i],wav);}return}
  // The native worker's engine failure on one item is not the item's verdict: it reruns on Python.
  if engine==Engine::Rust&&e["error"]["code"].as_str().is_some_and(engine::eligible_code){run.deferred.push(i);run.item_code=e["error"]["code"].as_str().map(str::to_string);return}
  run.pending.remove(&i);let jid=&ids[i];
  let outcome=(||->Result<()>{if !e["error"].is_null(){return Err(format!("{}: {}",e["error"]["code"].as_str().unwrap_or("WORKER_ERROR"),e["error"]["message"].as_str().unwrap_or("Lỗi worker")))}
   let mut result=e["result"].clone();result["engine"]=json!(engine.name());result["fallback"]=json!(fell_back);
   if let Some(state)=request["payload"]["items"][i]["voice_state"].as_str(){result["voice_state"]=json!(state);}
   // The models cannot be used as they are, so they count as not installed and are offered again.
   if result["reading_check"]=="damaged"&&s.models==s.root.join("models"){let _=fs::remove_file(model_path(s,"reading-check")?.join("installed.json"));}
   // How long a take that ran alone took: what the time of the next ones is judged by.
   if let (1,Some(t))=(ids.len(),run.since){result["took_ms"]=json!(t.elapsed().as_millis() as u64);}
   let out=PathBuf::from(request["output_dir"].as_str().ok_or("INVALID_OUTPUT")?);import_output(s,&out,&mut result)?;s.finish(jid,result)?;Ok(())})();
  self.heard_out(jid,outcome.is_ok());if let Err(err)=outcome{let _=s.fail(jid,&err);}
 }
}
/// The audio in a file of the worker that nobody needs again; the file goes.
fn taken(out:&Path,path:&Value)->Result<Vec<u8>>{let p=validate_output(out,Path::new(path.as_str().ok_or("INVALID_OUTPUT")?))?;let a=fs::read(&p).map_err(|e|e.to_string())?;let _=fs::remove_file(p);Ok(a)}
/// The event that ends a request.
fn is_last(e:&Value)->bool{e["event"]=="result"||e["event"]=="error"}
/// The folder of a worker run that no job names; gone when it ends.
struct Gone(PathBuf);impl Drop for Gone{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
/// How one worker process ended and what it reported.
#[derive(Default)]
struct Attempt{result:Option<Value>,failure:Option<String>,code:Option<String>,exit:Option<i32>,pending:std::collections::HashSet<usize>,deferred:Vec<usize>,item_code:Option<String>,/** When the worker got the request. */since:Option<Instant>}
/// Why the native worker's run must be repeated on Python (code, exit code), or None when its outcome stands.
fn fallback_reason(run:&Attempt,request:&Value,is_tts:bool)->Option<(String,Option<i32>)>{
 if engine::native_only(request){return None}
 // An error about the input ends the run for good; an engine failure on an item reruns that item whatever else happened.
 let verdict=run.code.as_deref().is_some_and(|c|!engine::eligible_code(c));
 if is_tts&&!run.deferred.is_empty()&&!verdict{return Some((run.item_code.clone().unwrap_or_default(),run.exit))}
 if let Some(r)=&run.result{
  // Diarization that failed as a process (not a model check) while speakers were asked for: the whole transcription reruns. Not when it was
  // heard twice: Python hears once, and would put a worse transcript in the place of this one.
  let twice=request["payload"]["hear_model_path"].is_string()&&r["language"]=="vi"&&r["hear_error"].is_null();
  let diarize=request["operation"]=="stt"&&request["payload"]["diarize_model_path"].is_string()&&r["diarize_error_code"]=="DIARIZE_PROCESS"&&!twice;
  return diarize.then(||("DIARIZE_PROCESS".into(),run.exit))}
 match &run.code{Some(c)=>engine::eligible_code(c).then(||(c.clone(),run.exit)),None=>engine::eligible_exit(run.exit).then(||("WORKER_EXIT".into(),run.exit))}
}
