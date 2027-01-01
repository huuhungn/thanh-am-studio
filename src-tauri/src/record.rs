//! Recording a voice sample with the microphone, straight from Windows (WASAPI, shared mode, the default input): WebView2's own recording is
//! silent on some laptops. The recording lives in memory only until the user takes it as a sample, so one that is given up leaves no file.
use crate::{runtime::READING,store::{Result,Store},AppState};
use serde_json::{json,Value};
use std::sync::{Mutex,atomic::{AtomicBool,AtomicU64,Ordering}};
use tauri::{ipc::{Channel,Response},Manager,State};

/// The longest recording in seconds; keep it equal to LIMIT_S in src/RecordVoice.tsx.
pub const LIMIT_S:usize=30;
/// Cloning works on up to 8 seconds; with less than this there is hardly a voice to copy.
const MIN_S:usize=5;
/// Reads in a row that bring nothing, 10 ms each: a Bluetooth headset needs a few seconds to switch its microphone on.
const STALL:u32=600;
/// Microphone arrays have up to 8; more channels are not looked at.
const CHANNELS:usize=8;
/// Loudness of the loud parts (standard deviation, full scale is 1): -55 dB is an empty room or a muted microphone, -38 dB a voice too far away.
/// shortcut: chosen from typical levels, not measured on real microphones; adjust when users report a wrong message.
const SILENT:f32=0.0018;
const QUIET:f32=0.0126;
/// The share of samples at full scale from which a voice sounds broken; a single knock on the table stays below.
const CLIPPED:f32=0.0005;

/// Why there is no recording, or what is wrong with it, as `src/RecordVoice.tsx` knows it, and the Windows error code (0: none).
pub type Problem=(&'static str,i32);
#[derive(Clone,Copy,Debug,PartialEq)] pub enum Sample{U8,I16,I24,I32,F32}
impl Sample{
 fn size(self)->usize{match self{Self::U8=>1,Self::I16=>2,Self::I24=>3,Self::I32|Self::F32=>4}}
 fn value(self,b:&[u8])->f32{match self{
  Self::U8=>(b[0] as f32-128.0)/128.0,
  Self::I16=>i16::from_le_bytes([b[0],b[1]]) as f32/32768.0,
  Self::I24=>(i32::from_le_bytes([0,b[0],b[1],b[2]])>>8) as f32/8388608.0,
  Self::I32=>i32::from_le_bytes([b[0],b[1],b[2],b[3]]) as f32/2147483648.0,
  Self::F32=>{let v=f32::from_le_bytes([b[0],b[1],b[2],b[3]]);if v.is_finite(){v.clamp(-1.0,1.0)}else{0.0}}}}
}
#[derive(Clone,Copy,Debug,PartialEq)] pub struct Format{pub rate:usize,pub channels:usize,pub sample:Sample}
/// A `WAVEFORMATEX` or `WAVEFORMATEXTENSIBLE`, as bytes. None for anything but plain samples.
pub fn format_of(h:&[u8])->Option<Format>{
 let u16=|i:usize|Some(u16::from_le_bytes(h.get(i..i+2)?.try_into().ok()?));
 // The first two bytes of the extended format's GUID are the plain tag. 24 bits in a container of 32 sit at its top, so they read as 32.
 let tag=match u16(0)?{0xfffe=>u16(24)?,t=>t};let bits=u16(14)?;
 let sample=match (tag,bits){(1,8)=>Sample::U8,(1,16)=>Sample::I16,(1,24)=>Sample::I24,(1,32)=>Sample::I32,(3,32)=>Sample::F32,_=>return None};
 let (channels,rate)=(u16(2)? as usize,u32::from_le_bytes(h.get(4..8)?.try_into().ok()?) as usize);
 (channels>0&&(8000..=384_000).contains(&rate)&&u16(12)? as usize==channels*sample.size()).then_some(Format{rate,channels,sample})
}

/// Where the sound comes from: the microphone, or samples in a test. Tests never open the real one.
pub trait Input{
 fn format(&self)->Format;
 /// Appends the whole frames that came in since the last call; waits about 10 ms when there are none.
 fn read(&mut self,out:&mut Vec<u8>)->std::result::Result<(),Problem>;
}
/// Records until `end` says so (Ok: keep it, Err: give it up) or the limit is reached, one list of samples per channel. `level` gets the
/// loudest swing of the last tenth of a second (0 to 1) and the length so far in ms.
fn record(input:&mut dyn Input,end:&dyn Fn()->Option<std::result::Result<(),Problem>>,level:&mut dyn FnMut(f32,usize))->std::result::Result<Vec<Vec<f32>>,Problem>{
 let f=input.format();let size=f.sample.size();let mut got=vec![Vec::new();f.channels.min(CHANNELS)];let (mut raw,mut told,mut idle)=(Vec::new(),0,0);
 loop{
  if let Some(e)=end(){e?;break}
  raw.clear();input.read(&mut raw)?;
  if raw.is_empty(){idle+=1;if idle>STALL{return Err((if got[0].is_empty(){"failed"}else{"lost"},0))}continue}
  idle=0;for frame in raw.chunks_exact(size*f.channels){for (c,all) in got.iter_mut().enumerate(){all.push(f.sample.value(&frame[c*size..]));}}
  let n=got[0].len();
  // Half the distance between the extremes: a constant offset, which cheap microphones have, is no sound.
  if n-told>=f.rate/10{level(got.iter().map(|c|c[told..].iter().fold((1f32,-1f32),|(a,b),v|(a.min(*v),b.max(*v)))).map(|(a,b)|(b-a)/2.0).fold(0.0,f32::max),n*1000/f.rate);told=n;}
  if n>=LIMIT_S*f.rate{for c in &mut got{c.truncate(LIMIT_S*f.rate);}break}
 }
 Ok(got)
}
/// How loud the loud parts are: the standard deviation that a tenth of all 50 ms windows reach.
fn loudness(samples:&[f32],rate:usize)->f32{
 let mut all:Vec<f32>=samples.chunks(rate/20).map(|w|{let n=w.len() as f32;let mean=w.iter().sum::<f32>()/n;(w.iter().map(|v|(v-mean).powi(2)).sum::<f32>()/n).sqrt()}).collect();
 all.sort_by(f32::total_cmp);all.get(all.len()*9/10).copied().unwrap_or(0.0)
}
/// The recording as a mono 16-bit WAV at the microphone's own rate, unless there is nothing to use, its length in ms and what is wrong with it.
/// It is the loudest channel, not the mean: some laptops wire their two microphones against each other, and the mean of those is silence.
fn judge(channels:Vec<Vec<f32>>,rate:usize)->(Option<Vec<u8>>,usize,Option<Problem>){
 let (loud,best)=channels.into_iter().map(|c|(loudness(&c,rate),c)).max_by(|a,b|a.0.total_cmp(&b.0)).unwrap_or_default();let ms=best.len()*1000/rate;
 if ms<1000||loud>=SILENT&&ms<MIN_S*1000{return (None,ms,Some(("short",0)))}
 if loud<SILENT{return (None,ms,Some(("silent",0)))}
 let clipped=best.iter().filter(|v|v.abs()>=0.99).count() as f32/best.len() as f32;
 (Some(wav(&best,rate as u32)),ms,if clipped>CLIPPED{Some(("clipping",0))}else if loud<QUIET{Some(("quiet",0))}else{None})
}
fn wav(samples:&[f32],rate:u32)->Vec<u8>{
 let size=samples.len() as u32*2;let mut out=Vec::with_capacity(44+size as usize);
 out.extend(b"RIFF");out.extend((36+size).to_le_bytes());out.extend(b"WAVEfmt ");out.extend(16u32.to_le_bytes());out.extend([1,0,1,0]);
 out.extend(rate.to_le_bytes());out.extend((rate*2).to_le_bytes());out.extend([2,0,16,0]);out.extend(b"data");out.extend(size.to_le_bytes());
 for v in samples{out.extend(((v*32767.0).round() as i16).to_le_bytes());}out
}

/// The one recording there can be: the one that runs, or the last one until it is used or given up.
#[derive(Default)] pub struct Recorder{
 /// Counts recordings: one that is not the latest gives itself up.
 run:AtomicU64,
 stop:AtomicBool,
 wav:Mutex<Option<Vec<u8>>>,
}
impl Recorder{
 /// The page starts over and shows no recorder: nothing may listen behind it.
 pub fn page_left(&self){self.next();}
 fn next(&self)->u64{let mut wav=self.wav.lock().unwrap();*wav=None;self.stop.store(false,Ordering::Relaxed);self.run.fetch_add(1,Ordering::Relaxed)+1}
 /// Records from what `open` gives until `stop`, the limit, or a reason to give it up; the input is closed when this returns.
 fn record<I:Input>(&self,open:impl FnOnce()->std::result::Result<I,Problem>,hidden:&dyn Fn()->bool,level:&mut dyn FnMut(f32,usize))->Value{
  let mine=self.next();
  let end=||if self.run.load(Ordering::Relaxed)!=mine{Some(Err(("dropped",0)))}else if hidden(){Some(Err(("hidden",0)))}else{self.stop.load(Ordering::Relaxed).then_some(Ok(()))};
  let got=open().and_then(|mut input|{let rate=input.format().rate;record(&mut input,&end,level).map(|c|(c,rate))});
  let (wav,ms,mut problem)=match got{Ok((c,rate))=>judge(c,rate),Err(p)=>(None,0,Some(p))};
  let mut kept=self.wav.lock().unwrap();if self.run.load(Ordering::Relaxed)==mine{*kept=wav;}else{problem=Some(("dropped",0));}
  json!({"duration_ms":ms,"problem":problem.map(|p|p.0),"code":problem.filter(|p|p.1!=0).map(|p|format!("{:08X}",p.1))})
 }
 /// Makes the recording a sample, exactly as a file that was picked, and forgets it here.
 fn keep(&self,store:&Store)->Result<Value>{
  let mut wav=self.wav.lock().unwrap();let bytes=wav.as_ref().ok_or("NO_RECORDING")?;
  // In a folder that the next start clears should Vang be killed right here.
  let dir=store.root.join("jobs").join(format!("{READING}{}",uuid::Uuid::new_v4()));let file=dir.join(chrono::Local::now().format("Giọng thu %d-%m %Hh%Mp%S.wav").to_string());
  let done=std::fs::create_dir_all(&dir).and_then(|()|std::fs::write(&file,bytes)).map_err(|e|e.to_string()).and_then(|()|store.import_asset(&file));
  let _=std::fs::remove_dir_all(&dir);let asset=done?;*wav=None;Ok(asset)
 }
}

/// Records with the default microphone until `record_stop`, `record_drop`, the limit, or the window is hidden or minimized.
#[tauri::command] pub async fn record_start(on_level:Channel<Value>,window:tauri::WebviewWindow)->Result<Value>{
 #[cfg(windows)] let hidden={use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic,IsWindowVisible};let w=window.hwnd().map_err(|e|e.to_string())?.0 as isize;move||unsafe{IsWindowVisible(w as _)==0||IsIconic(w as _)!=0}};
 #[cfg(not(windows))] let hidden=||false;
 tauri::async_runtime::spawn_blocking(move||window.state::<Recorder>().record(open,&hidden,&mut|level,ms|{let _=on_level.send(json!({"level":level,"ms":ms}));})).await.map_err(|e|e.to_string())
}
/// Ends the recording; `record_start` then returns.
#[tauri::command(async)] pub fn record_stop(r:State<Recorder>){r.stop.store(true,Ordering::Relaxed);}
/// Ends the recording that runs, if any, and forgets the last one.
#[tauri::command(async)] pub fn record_drop(r:State<Recorder>){r.next();}
/// The last recording, to listen to.
#[tauri::command(async)] pub fn record_audio(r:State<Recorder>)->Result<Response>{Ok(Response::new(r.wav.lock().unwrap().clone().ok_or("NO_RECORDING")?))}
#[tauri::command(async)] pub fn record_keep(r:State<Recorder>,s:State<AppState>)->Result<Value>{r.keep(&s.store)}
/// The page of the Windows settings that lets applications use the microphone; nothing from the page can change the address.
#[tauri::command] pub fn open_mic_settings()->Result<()>{std::process::Command::new(crate::explorer()).arg("ms-settings:privacy-microphone").spawn().map(|_|()).map_err(|e|e.to_string())}

#[cfg(not(windows))] fn open()->std::result::Result<Never,Problem>{Err(("failed",0))}
#[cfg(not(windows))] enum Never{}
#[cfg(not(windows))] impl Input for Never{fn format(&self)->Format{match *self{}}fn read(&mut self,_:&mut Vec<u8>)->std::result::Result<(),Problem>{match *self{}}}
#[cfg(windows)] use wasapi::open;
#[cfg(windows)] mod wasapi{
 use super::{format_of,Format,Input,Problem,Sample};
 use windows::{core::{Error,HRESULT},Win32::{Foundation::E_ACCESSDENIED,Media::Audio::*,System::Com::*}};
 const E_NOTFOUND:HRESULT=HRESULT(0x80070490_u32 as _);
 pub fn problem(code:HRESULT)->Problem{(match code{E_NOTFOUND=>"none",E_ACCESSDENIED=>"blocked",AUDCLNT_E_DEVICE_IN_USE=>"busy",AUDCLNT_E_DEVICE_INVALIDATED|AUDCLNT_E_RESOURCES_INVALIDATED=>"lost",_=>"failed"},code.0)}
 fn why(e:Error)->Problem{problem(e.code())}
 pub struct Microphone{client:IAudioClient,capture:IAudioCaptureClient,format:Format}
 pub fn open()->Result<Microphone,Problem>{unsafe{
  let _=CoInitializeEx(None,COINIT_MULTITHREADED);
  let devices:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).map_err(why)?;
  let client:IAudioClient=devices.GetDefaultAudioEndpoint(eCapture,eConsole).map_err(why)?.Activate(CLSCTX_ALL,None).map_err(why)?;
  // Shared mode takes the format Windows mixes in, whatever the device itself does.
  let mix=client.GetMixFormat().map_err(why)?;
  let format=format_of(std::slice::from_raw_parts(mix.cast(),size_of::<WAVEFORMATEX>()+(*mix).cbSize as usize));
  let ready=client.Initialize(AUDCLNT_SHAREMODE_SHARED,0,10_000_000,0,mix,None);CoTaskMemFree(Some(mix.cast()));ready.map_err(why)?;
  let capture=client.GetService().map_err(why)?;let mic=Microphone{client,capture,format:format.ok_or(("failed",0))?};
  mic.client.Start().map_err(why)?;Ok(mic)
 }}
 impl Input for Microphone{
  fn format(&self)->Format{self.format}
  fn read(&mut self,out:&mut Vec<u8>)->Result<(),Problem>{unsafe{
   while self.capture.GetNextPacketSize().map_err(why)?>0{
    let (mut data,mut frames,mut flags)=(std::ptr::null_mut(),0,0);self.capture.GetBuffer(&mut data,&mut frames,&mut flags,None,None).map_err(why)?;
    let size=frames as usize*self.format.channels*self.format.sample.size();
    // Marked silent, the buffer holds anything.
    if flags&AUDCLNT_BUFFERFLAGS_SILENT.0 as u32!=0||data.is_null(){out.resize(out.len()+size,if self.format.sample==Sample::U8{128}else{0});}else{out.extend_from_slice(std::slice::from_raw_parts(data,size));}
    self.capture.ReleaseBuffer(frames).map_err(why)?;
   }
   if out.is_empty(){std::thread::sleep(std::time::Duration::from_millis(10));}Ok(())
  }}
 }
 impl Drop for Microphone{fn drop(&mut self){unsafe{let _=self.client.Stop();}}}
}

/// Every test feeds samples of its own: none opens the microphone.
#[cfg(test)] mod tests{
 use super::*;use std::cell::Cell;
 const F:Format=Format{rate:16000,channels:1,sample:Sample::F32};
 /// 50 ms per read, `sound(frame, channel)`, then nothing more or `after`.
 struct Fake<S>{format:Format,frames:usize,at:usize,sound:S,after:Option<Problem>}
 impl<S:Fn(usize,usize)->f32> Input for Fake<S>{
  fn format(&self)->Format{self.format}
  fn read(&mut self,out:&mut Vec<u8>)->std::result::Result<(),Problem>{
   if self.at>=self.frames{return self.after.map_or(Ok(()),Err)}
   for i in self.at..(self.at+self.format.rate/20).min(self.frames){for c in 0..self.format.channels{let v=(self.sound)(i,c);match self.format.sample{
    Sample::U8=>out.push((v*127.0+128.0) as u8),Sample::I16=>out.extend(((v*32767.0) as i16).to_le_bytes()),Sample::I24=>out.extend(&((v*8388607.0) as i32).to_le_bytes()[..3]),
    Sample::I32=>out.extend(((v as f64*2147483647.0) as i32).to_le_bytes()),Sample::F32=>out.extend(v.to_le_bytes())}}}
   self.at+=self.format.rate/20;Ok(())
  }
 }
 fn tone(level:f32,rate:usize)->impl Fn(usize,usize)->f32{move|i,_|(i as f32*220.0*std::f32::consts::TAU/rate as f32).sin()*level}
 fn seconds<S:Fn(usize,usize)->f32>(format:Format,s:usize,sound:S)->Fake<S>{Fake{format,frames:s*format.rate,at:0,sound,after:None}}
 /// Records `input` and stops once `s` seconds are there.
 fn run<S:Fn(usize,usize)->f32>(r:&Recorder,input:Fake<S>,s:usize)->Value{r.record(||Ok(input),&||false,&mut|_,ms|if ms>=s*1000{r.stop.store(true,Ordering::Relaxed)})}
 fn samples(r:&Recorder)->Vec<i16>{r.wav.lock().unwrap().as_ref().unwrap()[44..].chunks(2).map(|b|i16::from_le_bytes([b[0],b[1]])).collect()}
 fn header(tag:u16,channels:u16,rate:u32,bits:u16,extended:Option<u16>)->Vec<u8>{
  let mut h=Vec::new();h.extend(if extended.is_some(){0xfffe}else{tag}.to_le_bytes());h.extend(channels.to_le_bytes());h.extend(rate.to_le_bytes());h.extend(0u32.to_le_bytes());h.extend((channels*bits/8).to_le_bytes());h.extend(bits.to_le_bytes());
  if let Some(valid)=extended{h.extend(22u16.to_le_bytes());h.extend(valid.to_le_bytes());h.extend(3u32.to_le_bytes());h.extend(tag.to_le_bytes());h.extend([0,0,0,0,0x10,0,0x80,0,0,0xaa,0,0x38,0x9b,0x71]);}else{h.extend(0u16.to_le_bytes());}h
 }
 #[test] fn every_plain_format_of_windows_is_read_and_nothing_else(){
  let f=|rate,channels,sample|Some(Format{rate,channels,sample});
  assert_eq!(format_of(&header(3,2,48000,32,Some(32))),f(48000,2,Sample::F32));assert_eq!(format_of(&header(1,4,44100,32,Some(24))),f(44100,4,Sample::I32));
  assert_eq!(format_of(&header(1,1,16000,16,None)),f(16000,1,Sample::I16));assert_eq!(format_of(&header(1,2,96000,24,None)),f(96000,2,Sample::I24));assert_eq!(format_of(&header(1,1,8000,8,None)),f(8000,1,Sample::U8));
  for bad in [header(2,1,8000,4,None),header(3,1,48000,64,None),header(1,0,48000,16,None),header(1,1,0,16,None),header(1,1,u32::MAX,16,None),header(3,2,48000,32,Some(32))[..20].to_vec(),vec![],{let mut h=header(1,2,48000,16,None);h[12]=9;h}]{assert_eq!(format_of(&bad),None,"{bad:?}");}
 }
 #[test] fn each_format_becomes_a_mono_wav_with_the_same_sound(){
  for sample in [Sample::U8,Sample::I16,Sample::I24,Sample::I32,Sample::F32]{for (rate,channels) in [(8000,1),(44100,2),(48000,4),(192000,1)]{
   let r=Recorder::default();let format=Format{rate,channels,sample};let v=run(&r,seconds(format,9,tone(0.5,rate)),6);
   assert_eq!(v,json!({"duration_ms":6000,"problem":null,"code":null}),"{format:?}");
   {let wav=r.wav.lock().unwrap();let wav=wav.as_ref().unwrap();assert_eq!((&wav[..4],&wav[8..16],wav.len()),(&b"RIFF"[..],&b"WAVEfmt "[..],44+rate*12));assert_eq!(wav[22..28],[&[1,0][..],&(rate as u32).to_le_bytes()].concat());}
   let expect=tone(0.5,rate);for (i,v) in samples(&r).iter().enumerate().step_by(997){assert!((*v as f32/32767.0-expect(i,0)).abs()<0.02,"{format:?} sample {i}");}
  }}
 }
 #[test] fn the_sample_is_the_loudest_channel_so_microphones_wired_against_each_other_do_not_cancel_out(){
  let two=Format{channels:2,..F};let r=Recorder::default();let t=tone(0.3,F.rate);
  assert_eq!(run(&r,seconds(two,6,|i,c|if c==0{t(i,0)}else{-t(i,0)}),6)["problem"],json!(null));assert!(samples(&r).iter().any(|v|*v>9000));
  assert_eq!(run(&r,seconds(two,6,|i,c|if c==0{0.0}else{t(i,0)}),6)["problem"],json!(null));assert!(samples(&r).iter().any(|v|*v>9000));
 }
 #[test] fn silence_a_quiet_voice_a_broken_one_and_a_short_one_are_told_apart(){
  let t=|level|tone(level,F.rate);let r=Recorder::default();
  // Nothing to use: nothing is kept. A constant offset is no sound.
  for (v,why) in [(run(&r,seconds(F,8,|_,_|0.0),8),"silent"),(run(&r,seconds(F,8,|_,_|0.2),8),"silent"),(run(&r,seconds(F,8,t(0.001)),8),"silent"),(run(&r,seconds(F,8,t(0.3)),3),"short"),(run(&r,seconds(F,8,|_,_|0.0),0),"short")]{assert_eq!(v["problem"],json!(why));assert!(r.wav.lock().unwrap().is_none(),"{why}");}
  // Usable all the same: the user decides.
  let loud=t(2.0);for (v,why) in [(run(&r,seconds(F,8,t(0.01)),8),json!("quiet")),(run(&r,seconds(F,8,|i,c|loud(i,c).clamp(-1.0,1.0)),8),json!("clipping"))]{assert_eq!(v["problem"],why);assert!(r.wav.lock().unwrap().is_some(),"{why}");}
  // Pauses between the words are no silence, and one knock is no broken recording.
  let voice=t(0.2);let v=run(&r,seconds(F,8,|i,c|if i==5000{1.0}else if (i/F.rate).is_multiple_of(2){voice(i,c)}else{0.0}),8);assert_eq!(v["problem"],json!(null));
 }
 #[test] fn the_level_follows_the_voice_and_ignores_an_offset(){
  let r=Recorder::default();let seen=std::cell::RefCell::new(vec![]);let t=tone(0.25,F.rate);
  r.record(||Ok(seconds(F,2,|i,c|if i<F.rate{0.4}else{0.4+t(i,c)})),&||false,&mut|l,ms|{seen.borrow_mut().push((ms,l));if ms>=2000{r.stop.store(true,Ordering::Relaxed)}});
  let seen=seen.into_inner();assert_eq!(seen.iter().map(|s|s.0).collect::<Vec<_>>(),(1..=20).map(|n|n*100).collect::<Vec<_>>());
  assert!(seen[..10].iter().all(|s|s.1<0.001)&&seen[10..].iter().all(|s|(s.1-0.25).abs()<0.01),"{seen:?}");
 }
 #[test] fn it_ends_by_itself_at_the_limit(){
  let r=Recorder::default();let v=r.record(||Ok(seconds(F,60,tone(0.3,F.rate))),&||false,&mut|_,_|{});
  assert_eq!(v,json!({"duration_ms":LIMIT_S*1000,"problem":null,"code":null}));assert_eq!(samples(&r).len(),LIMIT_S*F.rate);
  assert!(include_str!("../../src/RecordVoice.tsx").contains(&format!("LIMIT_S={LIMIT_S};")));
 }
 #[test] fn a_microphone_that_is_missing_blocked_busy_or_unplugged_leaves_no_recording(){
  let r=Recorder::default();
  let v=r.record(||Err::<Fake<fn(usize,usize)->f32>,_>(("blocked",0x80070005_u32 as i32)),&||false,&mut|_,_|{});assert_eq!(v,json!({"duration_ms":0,"problem":"blocked","code":"80070005"}));
  let gone=Fake{after:Some(("lost",0)),..seconds(F,7,tone(0.3,F.rate))};assert_eq!(r.record(||Ok(gone),&||false,&mut|_,_|{})["problem"],json!("lost"));assert!(r.wav.lock().unwrap().is_none());
  // No error, but nothing comes (any more).
  assert_eq!(r.record(||Ok(seconds(F,0,|_,_|0.0)),&||false,&mut|_,_|{})["problem"],json!("failed"));
  assert_eq!(r.record(||Ok(seconds(F,7,tone(0.3,F.rate))),&||false,&mut|_,_|{})["problem"],json!("lost"));assert!(r.wav.lock().unwrap().is_none());
 }
 #[cfg(windows)] #[test] fn the_errors_of_windows_are_named(){
  use windows::{core::HRESULT,Win32::Media::Audio::*};
  for (code,name) in [(HRESULT(0x80070490_u32 as _),"none"),(HRESULT(0x80070005_u32 as _),"blocked"),(AUDCLNT_E_DEVICE_IN_USE,"busy"),(AUDCLNT_E_DEVICE_INVALIDATED,"lost"),(AUDCLNT_E_UNSUPPORTED_FORMAT,"failed")]{assert_eq!(wasapi::problem(code),(name,code.0));}
 }
 #[test] fn a_hidden_window_a_closed_form_and_a_newer_recording_give_it_up(){
  let (r,read)=(Recorder::default(),Cell::new(0));let long=||seconds(F,60,tone(0.3,F.rate));
  let v=r.record(||Ok(long()),&||{read.set(read.get()+1);read.get()>40},&mut|_,_|{});assert_eq!(v["problem"],json!("hidden"));assert!(r.wav.lock().unwrap().is_none()&&read.get()==41);
  let v=r.record(||Ok(long()),&||false,&mut|_,ms|{assert!(ms<=6000);if ms==6000{r.next();}});assert_eq!(v["problem"],json!("dropped"));assert!(r.wav.lock().unwrap().is_none());
  // The newer one ends first and is kept; the older one must not take its place, nor a stop meant for the newer one keep the older.
  let v=r.record(||Ok(long()),&||false,&mut|_,ms|if ms==6000{assert_eq!(run(&r,seconds(F,9,tone(0.1,F.rate)),7)["duration_ms"],json!(7000));});
  assert_eq!(v["problem"],json!("dropped"));assert_eq!(samples(&r).len(),7*F.rate);
  r.next();assert!(r.wav.lock().unwrap().is_none());
 }
 #[test] fn a_kept_recording_is_an_asset_like_a_picked_file_and_leaves_nothing_else(){
  let dir=tempfile::tempdir().unwrap();let store=Store::open(dir.path()).unwrap();let r=Recorder::default();
  assert_eq!(r.keep(&store),Err("NO_RECORDING".into()));
  run(&r,seconds(F,9,tone(0.3,F.rate)),6);assert_eq!(std::fs::read_dir(dir.path().join("assets")).unwrap().count(),0,"nothing on disk before it is taken");
  let wav=r.wav.lock().unwrap().clone().unwrap();let a=r.keep(&store).unwrap();
  assert_eq!(std::fs::read(a["path"].as_str().unwrap()).unwrap(),wav);let name=a["name"].as_str().unwrap();assert!(name.starts_with("Giọng thu ")&&name.ends_with(".wav"),"{name}");
  assert_eq!(std::fs::read_dir(dir.path().join("jobs")).unwrap().count(),0);assert!(r.wav.lock().unwrap().is_none());
  store.save_voice(json!({"id":"v","name":"Của tôi","kind":"reference","reference_asset_id":a["id"],"consent":true,"engine_voice_id":null})).unwrap();
 }
}
