use std::time::Duration;
use vang::{store::Store,runtime::{prepare_request,transcript_rows,validate_output}};
use serde_json::json;
use sha2::{Digest,Sha256};
#[test]
fn stt_resolves_asset_id_and_never_trusts_payload_path(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("input.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let j=s.enqueue("stt",None,json!({"asset_id":a["id"],"input_path":"C:/secret","model_id":"whisper-small","language":"vi"})).unwrap();
 let r=prepare_request(&s,&j,None).unwrap();assert_eq!(r["payload"]["input_path"],a["path"]);
 assert_eq!(r["protocol"],1);assert_eq!(r["operation"],"stt");
}
/// An FFmpeg that writes `out.wav` beside it, or fails when there is none, and writes what each run was asked for to `runs.txt`.
#[cfg(windows)] fn stand_in(dir:&std::path::Path)->std::path::PathBuf{let p=dir.join("ffmpeg.cmd");std::fs::write(&p,"@echo off\r\n>>\"%~dp0runs.txt\" echo %*\r\n:next\r\nif not \"%~2\"==\"\" (shift /1 & goto next)\r\ncopy /y \"%~dp0out.wav\" \"%~1\" >nul 2>&1\r\n").unwrap();p}
/// The start of an M4A; one that was only renamed keeps it.
#[cfg(windows)] const M4A:&[u8]=b"\0\0\0\x18ftypM4A \0\0\0\0";
#[cfg(windows)] #[test]
fn a_voice_sample_no_worker_can_read_is_made_a_wav_once_whatever_its_name_says(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(&t.path().join("data")).unwrap();let ffmpeg=stand_in(t.path());std::fs::write(t.path().join("out.wav"),b"RIFF0000WAVE decoded").unwrap();
 let asked=|name:&str,bytes:&[u8],kind:&str|{let p=t.path().join(name);std::fs::write(&p,bytes).unwrap();let a=s.import_asset(&p).unwrap();let own=s.save_voice(json!({"id":name,"name":name,"kind":"reference","reference_asset_id":a["id"],"consent":true,"engine_voice_id":null})).unwrap();
  let j=s.enqueue(kind,None,if kind=="tts"{json!({"text":"câu","voice_id":own["id"]})}else{json!({"asset_id":a["id"]})}).unwrap();(a,prepare_request(&s,&j,Some(&ffmpeg)).unwrap()["payload"]["reference_path"].clone())};
 let runs=||std::fs::read_to_string(t.path().join("runs.txt")).unwrap_or_default().lines().count();
 let (_,made)=asked("mẫu của tôi.m4a",M4A,"clone_preview");let path=std::path::Path::new(made.as_str().unwrap());
 assert_eq!(path.extension().unwrap(),"wav");assert_eq!(std::fs::read(path).unwrap(),b"RIFF0000WAVE decoded");assert_eq!(runs(),1);
 assert_eq!(asked("đổi tên.mp3",&[M4A,b"another"].concat(),"tts").1.as_str().unwrap().rsplit('.').next(),Some("wav"),"a renamed M4A is still an M4A");assert_eq!(runs(),2);
 assert_eq!(asked("mẫu của tôi.m4a",M4A,"tts").1,made,"reading with the voice takes the same file");assert_eq!(runs(),2,"and does not decode it again");
 for (name,bytes) in [("a.mp3",b"ID3\x04\0\0\0\0\0\0aa".as_slice()),("b.mp3",b"\xff\xfb\x90\x64\0\0\0\0\0\0\0\0"),("a.wav",b"RIFF0000WAVE"),("a.flac",b"fLaC\0\0\0\x22aaaa"),("a.ogg",b"OggS\0\x02\0\0\0\0\0\0"),("a.aiff",b"FORM0000AIFF")]{let (a,path)=asked(name,bytes,"clone_preview");assert_eq!(path,a["path"],"{name} goes to the worker as it is");}
 assert_eq!(runs(),2);
 asked("a.aac",b"\xff\xf1\x50\x80\0\0\0\0\0\0\0\0","clone_preview");assert_eq!(runs(),3,"bare AAC looks much like an MP3");
 asked("b.aac",b"ID3\x04\0\0\0\0\0\x02ab\xff\xf1\x50\x80","clone_preview");assert_eq!(runs(),4,"and so does one with a tag before it");
 asked("c.mp3",b"ID3\x04\0\0\0\0\0\x02ab\xff\xfb\x90\x64","clone_preview");assert_eq!(runs(),4);
 for line in std::fs::read_to_string(t.path().join("runs.txt")).unwrap().lines(){
  let before=line.split(" -i ").next().unwrap();let formats=before.split("-format_whitelist ").nth(1).unwrap();
  assert!(before.contains("-protocol_whitelist file ")&&formats.contains("mov")&&!["hls","dash","concat"].iter().any(|f|formats.contains(f)),"a playlist may not send FFmpeg to other files: {line}");
 }
}
#[test]
fn a_reading_with_an_own_voice_says_where_the_worker_keeps_what_it_made_of_it(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();let p=t.path().join("mẫu.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 s.save_voice(json!({"id":"own","name":"own","kind":"reference","reference_asset_id":a["id"],"consent":true})).unwrap();
 let asked=|voice:&str|{let j=s.enqueue("tts",None,json!({"text":"câu","voice_id":voice,"voice_cache":"C:/elsewhere"})).unwrap();prepare_request(&s,&j,None).unwrap()["payload"]["voice_cache"].clone()};
 assert_eq!(asked("own"),json!(t.path().join("samples").join(format!("{}.{}.voice",a["id"].as_str().unwrap(),env!("CARGO_PKG_VERSION")))));
 assert!(asked("Hải Đăng").is_null(),"a built-in voice has nothing to work out");
}
#[test]
fn a_voice_is_made_of_all_its_recordings_and_read_with_from_then_on(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();let pack=s.models.join("vieneu-v3");std::fs::create_dir_all(&pack).unwrap();std::fs::write(pack.join("installed.json"),"pack").unwrap();
 let ids:Vec<_>=(0..3).map(|i|{let p=t.path().join(format!("{i}.wav"));std::fs::write(&p,format!("RIFF000{i}WAVE")).unwrap();s.import_asset(&p).unwrap()["id"].clone()}).collect();
 s.save_voice(json!({"id":"own","name":"own","kind":"reference","reference_asset_id":ids[1],"more_asset_ids":[ids[0],ids[2]],"consent":true})).unwrap();
 let fit=s.enqueue("voice_fit",None,json!({"voice_id":"own","name":"own"})).unwrap();let r=prepare_request(&s,&fit,None).unwrap();
 assert_eq!(r["operation"],"voice_fit");assert!(vang::engine::native_only(&r),"Python cannot make one");
 assert_eq!(r["payload"]["recordings"].as_array().unwrap().iter().map(|r|r["id"].clone()).collect::<Vec<_>>(),[&ids[1],&ids[0],&ids[2]].map(Clone::clone));
 assert!(r["payload"]["recordings"][0]["path"].as_str().is_some_and(|p|std::path::Path::new(p).is_file()));
 assert_eq!(prepare_request(&s,&json!({"id":"x","kind":"voice_fit","payload":{"voice_id":"Hải Đăng"}}),None).unwrap_err(),"VOICE_NOT_FOUND");
 // A reading with this voice waits for it, and one with another voice that is asked for later goes after the two.
 let tts=s.enqueue("tts",None,json!({"text":"câu","voice_id":"own"})).unwrap();let other=s.enqueue("tts",None,json!({"text":"câu","voice_id":"Hải Đăng"})).unwrap();
 assert_eq!(s.claim_next().unwrap().unwrap()["id"],fit["id"]);assert_eq!(s.claim_queued("tts",9,false).unwrap().iter().map(|j|&j["id"]).collect::<Vec<_>>(),[&tts["id"],&other["id"]]);
 let kept=||prepare_request(&s,&tts,None).unwrap()["payload"]["voice_cache"].as_str().unwrap().to_string();let lead=kept();
 let made=t.path().join("made");let body=[1u8;64];std::fs::write(&made,[&Sha256::new().chain_update("pack").chain_update(body).finalize()[..],&body].concat()).unwrap();
 s.set_fitted("own",vang::fitted::record(&made,&json!([{"id":ids[0],"used":true}])).unwrap()).unwrap();
 assert_ne!(kept(),lead);assert_eq!(std::fs::read(kept()).unwrap(),std::fs::read(&made).unwrap());
 std::fs::write(pack.join("installed.json"),"another pack").unwrap();assert_eq!(kept(),lead,"it reads from the first recording until the voice is made again");
}
#[cfg(windows)] #[test]
fn a_voice_sample_without_sound_says_so_and_leaves_nothing_behind(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(&t.path().join("data")).unwrap();let ffmpeg=stand_in(t.path());
 let p=t.path().join("phim.mp4");std::fs::write(&p,b"\0\0\0\x18ftypisom\0\0\0\0").unwrap();let a=s.import_asset(&p).unwrap();
 let j=s.enqueue("clone_preview",None,json!({"asset_id":a["id"]})).unwrap();
 assert!(prepare_request(&s,&j,Some(&ffmpeg)).unwrap_err().starts_with("SAMPLE_UNREADABLE"));
 assert_eq!(std::fs::read_dir(t.path().join("data/samples")).unwrap().count(),0);
 std::fs::remove_file(a["path"].as_str().unwrap()).unwrap();
 assert_eq!(prepare_request(&s,&j,Some(&ffmpeg)).unwrap()["payload"]["reference_path"],a["path"],"the worker says that a file is gone");
}
/// A film as a voice sample, and a job that makes a voice of it.
#[cfg(windows)] fn film(t:&std::path::Path)->(Store,serde_json::Value,serde_json::Value){
 let s=Store::open(&t.join("data")).unwrap();std::fs::create_dir_all(s.models.join("vieneu-v3")).unwrap();
 let p=t.join("phim.mp4");std::fs::write(&p,b"\0\0\0\x18ftypisom\0\0\0\0").unwrap();let a=s.import_asset(&p).unwrap();
 s.save_voice(json!({"id":"own","name":"own","kind":"reference","reference_asset_id":a["id"],"consent":true})).unwrap();
 let fit=s.enqueue("voice_fit",None,json!({"voice_id":"own","name":"own"})).unwrap();(s,a,fit)
}
#[cfg(windows)] #[test]
fn a_full_disk_or_an_ffmpeg_that_does_not_start_is_not_blamed_on_the_recording(){
 let t=tempfile::tempdir().unwrap();let (s,a,fit)=film(t.path());let p=t.path().join("ffmpeg.cmd");
 let run=|script:&str|{std::fs::write(&p,format!("@echo off\r\n{script}\r\n")).unwrap();prepare_request(&s,&fit,Some(&p))};
 assert_eq!(run("exit 1").unwrap()["payload"]["recordings"],json!([{"id":a["id"],"path":a["path"]}]),"the worker names what has no sound");
 // it reads the sound, but cannot write it
 let full=run(":next\r\nif not \"%~2\"==\"\" (shift /1 & goto next)\r\nif \"%~1\"==\"-\" exit 0\r\nexit 1");
 // 0xC0000135: a DLL is missing
 for (why,got) in [("full",full),("crash",run("exit -1073741515")),("missing",prepare_request(&s,&fit,None)),("gone",prepare_request(&s,&fit,Some(&t.path().join("no.exe"))))]{
  assert!(got.as_ref().is_err_and(|e|e.starts_with("SAMPLE_NOT_MADE")),"{why}: {got:?}");}
 assert_eq!(std::fs::read_dir(t.path().join("data/samples")).unwrap().count(),0);
}
#[cfg(windows)] #[test]
fn a_recording_deleted_while_ffmpeg_reads_it_is_gone_when_ffmpeg_is_done(){
 use std::os::windows::fs::OpenOptionsExt;
 let t=tempfile::tempdir().unwrap();let (s,a,fit)=film(t.path());let (p,path)=(t.path().join("ffmpeg.cmd"),a["path"].as_str().unwrap());std::fs::write(t.path().join("out.wav"),b"RIFF0000WAVE").unwrap();
 std::fs::write(&p,"@echo off\r\necho x>\"%~dp0began\"\r\n:wait\r\nping -n 1 127.0.0.1 >nul\r\nif not exist \"%~dp0go\" goto wait\r\n:next\r\nif not \"%~2\"==\"\" (shift /1 & goto next)\r\ncopy /y \"%~dp0out.wav\" \"%~1\" >nul 2>&1\r\n").unwrap();
 assert_eq!(s.claim_next().unwrap().unwrap()["id"],fit["id"]);
 std::thread::scope(|scope|{
  let made=scope.spawn(||prepare_request(&s,&fit,Some(&p)));while !t.path().join("began").exists(){std::thread::sleep(std::time::Duration::from_millis(10));}
  let open=std::fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap(); // as FFmpeg has it open: nobody may delete it
  s.delete_voice("own").unwrap();assert!(std::path::Path::new(path).is_file());drop(open);
  std::fs::write(t.path().join("go"),"").unwrap();assert_eq!(made.join().unwrap().unwrap_err(),"ASSET_NOT_FOUND");
 });
 assert!(!std::path::Path::new(path).exists());assert_eq!(std::fs::read_dir(t.path().join("data/samples")).unwrap().count(),0,"nor the sound taken from it");
}
#[test]
fn clone_preview_resolves_the_sample_and_the_voice_model_and_never_trusts_payload_paths(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("mẫu.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let j=s.enqueue("clone_preview",None,json!({"asset_id":a["id"],"reference_path":"C:/secret","model_path":"C:/elsewhere"})).unwrap();
 let r=prepare_request(&s,&j,None).unwrap();assert_eq!(r["operation"],"clone_preview");
 assert_eq!(r["payload"]["reference_path"],a["path"]);assert_eq!(r["payload"]["model_path"],json!(t.path().join("models").join("vieneu-v3")));
 assert_eq!(r["payload"]["output_name"],json!(format!("{}.wav",j["id"].as_str().unwrap())));
 let gone=s.enqueue("clone_preview",None,json!({"asset_id":"missing"})).unwrap();assert_eq!(prepare_request(&s,&gone,None).unwrap_err(),"ASSET_NOT_FOUND");
}
#[test]
fn model_id_is_allowlisted(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let j=s.enqueue("model_download",None,json!({"model_id":"../../secrets"})).unwrap();
 assert!(prepare_request(&s,&j,None).unwrap_err().starts_with("INVALID_MODEL"));
}
#[test]
fn worker_result_outside_job_dir_is_rejected(){
 let t=tempfile::tempdir().unwrap();let out=t.path().join("job");std::fs::create_dir(&out).unwrap();let file=t.path().join("other.wav");std::fs::write(&file,b"audio").unwrap();
 assert!(validate_output(&out,&file).unwrap_err().starts_with("INVALID_OUTPUT"));
 let good=out.join("audio.wav");std::fs::write(&good,b"audio").unwrap();assert!(validate_output(&out,&good).is_ok());
}
#[test]
fn tts_speed_is_bounded_and_forwarded(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let ok=s.enqueue("tts",None,json!({"text":"Xin chào","speed":1.1})).unwrap();
 assert_eq!(prepare_request(&s,&ok,None).unwrap()["payload"]["speed"],json!(1.1));
 let plain=s.enqueue("tts",None,json!({"text":"Xin chào"})).unwrap();
 assert_eq!(prepare_request(&s,&plain,None).unwrap()["payload"]["speed"],json!(1.0));
 for bad in [json!(0.1),json!(3.0)]{let j=s.enqueue("tts",None,json!({"text":"Xin chào","speed":bad})).unwrap();assert_eq!(prepare_request(&s,&j,None).unwrap_err(),"INVALID_SPEED");}
}
#[test]
fn a_careful_reading_names_the_listening_model_once_it_is_there(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();let ask=|p:serde_json::Value|prepare_request(&s,&s.enqueue("tts",None,p).unwrap(),None).unwrap()["payload"].clone();
 let r=ask(json!({"text":"Xin chào","careful":true,"listen_model_path":"C:/elsewhere"}));assert_eq!((&r["careful"],&r["listen_model_path"]),(&json!(true),&serde_json::Value::Null));
 let dir=t.path().join("models").join("reading-check");std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("installed.json"),"{}").unwrap();
 assert_eq!(ask(json!({"text":"Xin chào","careful":true}))["listen_model_path"],json!(dir));
 for quick in [json!({"text":"Xin chào"}),json!({"text":"Xin chào","careful":false})]{let r=ask(quick);assert!(r.get("careful").is_none()&&r.get("listen_model_path").is_none(),"a job from before reads once");}
}
#[test]
fn tts_take_check_uses_the_app_whisper_model_only_when_asked(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let on=s.enqueue("tts",None,json!({"text":"Xin chào","check":true,"check_model_path":"C:/elsewhere"})).unwrap();
 let r=prepare_request(&s,&on,None).unwrap();assert_eq!(r["payload"]["check_model_path"],json!(t.path().join("models").join("whisper-small")));
 let off=s.enqueue("tts",None,json!({"text":"Xin chào","check_model_path":"C:/elsewhere"})).unwrap();
 assert!(prepare_request(&s,&off,None).unwrap()["payload"]["check_model_path"].is_null());
}
#[test]
fn stt_diarization_uses_the_app_model_only_when_asked(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("input.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let on=s.enqueue("stt",None,json!({"asset_id":a["id"],"model_id":"whisper-small","diarize":true,"diarize_model_path":"C:/x"})).unwrap();
 assert_eq!(prepare_request(&s,&on,None).unwrap()["payload"]["diarize_model_path"],json!(t.path().join("models").join("diarization")));
 let off=s.enqueue("stt",None,json!({"asset_id":a["id"],"model_id":"whisper-small","diarize_model_path":"C:/x"})).unwrap();
 assert!(prepare_request(&s,&off,None).unwrap()["payload"]["diarize_model_path"].is_null());
}
#[test]
fn stt_hears_twice_only_when_the_job_asks(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("input.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let heard=|hear:serde_json::Value|{let j=s.enqueue("stt",None,json!({"asset_id":a["id"],"model_id":"whisper-small","hear":hear,"hear_model_path":"C:/x"})).unwrap();prepare_request(&s,&j,None).unwrap()["payload"]["hear_model_path"].clone()};
 assert_eq!(heard(json!(true)),json!(s.models.join("zipformer-vi")));
 // A job of an older version has no such field and runs as it did.
 for off in [json!(null),json!(false)]{assert!(heard(off).is_null());}
}
#[test]
fn doubtful_words_reach_the_transcript_row(){
 let rows=transcript_rows(&[json!({"start":0.0,"end":1.0,"text":"cấy quê","doubt":["quê"]}),json!({"start":1.0,"end":2.0,"text":"dạ"})]).unwrap();
 assert_eq!(rows[0]["doubt"],json!(["quê"]));assert!(rows[1].get("doubt").is_none());
}
#[test]
fn stt_speaker_count_is_bounded_and_needs_diarization(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("input.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let job=|extra:serde_json::Value|{let mut v=json!({"asset_id":a["id"],"model_id":"whisper-small"});for(k,x) in extra.as_object().unwrap(){v[k]=x.clone();}s.enqueue("stt",None,v).unwrap()};
 assert_eq!(prepare_request(&s,&job(json!({"diarize":true,"num_speakers":2})),None).unwrap()["payload"]["num_speakers"],json!(2));
 assert!(prepare_request(&s,&job(json!({"diarize":true})),None).unwrap()["payload"]["num_speakers"].is_null());
 assert!(prepare_request(&s,&job(json!({"num_speakers":2})),None).unwrap()["payload"]["num_speakers"].is_null());
 for bad in [json!(0),json!(9),json!(2.5),json!("2")]{assert_eq!(prepare_request(&s,&job(json!({"diarize":true,"num_speakers":bad})),None).unwrap_err(),"INVALID_SPEAKERS");}
}
#[test]
fn stt_speaker_range_is_validated_and_passed_only_when_diarizing(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("input.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let job=|extra:serde_json::Value|{let mut v=json!({"asset_id":a["id"],"model_id":"whisper-small"});for(k,x) in extra.as_object().unwrap(){v[k]=x.clone();}s.enqueue("stt",None,v).unwrap()};
 let pay=prepare_request(&s,&job(json!({"diarize":true,"min_speakers":2,"max_speakers":4})),None).unwrap()["payload"].clone();
 assert_eq!((&pay["min_speakers"],&pay["max_speakers"],&pay["num_speakers"]),(&json!(2),&json!(4),&json!(null)));
 let pay=prepare_request(&s,&job(json!({"diarize":true,"min_speakers":3})),None).unwrap()["payload"].clone();
 assert_eq!((&pay["min_speakers"],&pay["max_speakers"]),(&json!(3),&json!(null)));
 let pay=prepare_request(&s,&job(json!({"diarize":true,"min_speakers":3,"max_speakers":3})),None).unwrap()["payload"].clone();
 assert_eq!((&pay["min_speakers"],&pay["max_speakers"]),(&json!(3),&json!(3)));
 let pay=prepare_request(&s,&job(json!({"min_speakers":2,"max_speakers":4})),None).unwrap()["payload"].clone();
 assert!(pay["min_speakers"].is_null()&&pay["max_speakers"].is_null());
 for bad in [json!({"min_speakers":0}),json!({"max_speakers":9}),json!({"min_speakers":2.5}),json!({"max_speakers":"3"}),json!({"min_speakers":4,"max_speakers":3}),
  json!({"num_speakers":2,"min_speakers":1}),json!({"num_speakers":2,"max_speakers":3})]{
  let mut v=json!({"diarize":true});for(k,x) in bad.as_object().unwrap(){v[k]=x.clone();}
  assert_eq!(prepare_request(&s,&job(v),None).unwrap_err(),"INVALID_SPEAKERS","{bad}");}
}
#[test]
fn transcript_rows_carry_the_speaker_and_the_overlapping_speaker(){
 let rows=transcript_rows(&[json!({"start":0.0,"end":1.5,"text":"a","speaker":1,"overlap":0}),json!({"start":1.5,"end":2.0,"text":"b","speaker":0}),json!({"start":2.0,"end":3.0,"text":"c"})]).unwrap();
 assert_eq!((&rows[0]["speaker"],&rows[0]["overlap_speaker"],&rows[0]["end_ms"]),(&json!(1),&json!(0),&json!(1500.0)));
 assert_eq!((&rows[1]["speaker"],&rows[1]["overlap_speaker"]),(&json!(0),&json!(null)));
 assert_eq!((&rows[2]["speaker"],&rows[2]["overlap_speaker"]),(&json!(null),&json!(null)));
 assert_eq!(transcript_rows(&[json!({"start":1.0,"end":1.0,"text":"x"})]).unwrap_err(),"INVALID_TIMESTAMP");
}
#[test]
fn worker_crash_codes_get_a_plain_cause(){
 use vang::runtime::exit_hint;
 assert!(exit_hint(Some(0xC000001Du32 as i32)).contains("AVX"));
 assert!(exit_hint(Some(0xC0000017u32 as i32)).contains("hết bộ nhớ"));
 assert!(exit_hint(Some(0xC0000005u32 as i32)).contains("worker.log"));
 assert_eq!(exit_hint(Some(1)),"");assert_eq!(exit_hint(None),"");
}
#[cfg(windows)]
#[test]
fn worker_keeps_the_machine_awake_until_it_ends(){
 use windows_sys::Win32::System::Power::*;
 let awake=vang::runtime::Awake::hold();
 // SetThreadExecutionState returns the state it replaces.
 assert_ne!(unsafe{SetThreadExecutionState(ES_CONTINUOUS|ES_SYSTEM_REQUIRED)}&ES_SYSTEM_REQUIRED,0);
 drop(awake);
 assert_eq!(unsafe{SetThreadExecutionState(ES_CONTINUOUS)}&ES_SYSTEM_REQUIRED,0);
}
#[test]
fn render_format_is_allowlisted_to_the_export_formats(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let seg=json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}],"gap_ms":300});
 let job=|f:serde_json::Value|s.enqueue("render",None,json!({"segments":[seg],"format":f})).unwrap();
 for f in ["wav","mp3","m4a","flac","opus","m4b","mp4"]{assert_eq!(prepare_request(&s,&job(json!(f)),None).unwrap()["payload"]["format"],f)}
 for f in ["aac","ogg","wma"]{assert_eq!(prepare_request(&s,&job(json!(f)),None).unwrap_err(),"INVALID_FORMAT")}
 assert_eq!(prepare_request(&s,&s.enqueue("render",None,json!({"segments":[seg]})).unwrap(),None).unwrap()["payload"]["format"],"wav"); // no format: WAV as before
}
#[test]
fn a_cut_end_of_a_clip_fades_for_five_milliseconds_unless_its_passage_says_otherwise(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let fades=|cut:serde_json::Value|{let mut seg=json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}]});for(k,v) in cut.as_object().unwrap(){seg[k]=v.clone()}
  let r=prepare_request(&s,&s.enqueue("render",None,json!({"segments":[seg]})).unwrap(),None).unwrap();let c=&r["payload"]["clips"][0];(c["fade_in_ms"].as_f64().unwrap(),c["fade_out_ms"].as_f64().unwrap())};
 assert_eq!(fades(json!({"trim_start_ms":0,"trim_end_ms":null,"fade_in_ms":0,"fade_out_ms":0})),(0.0,0.0));
 assert_eq!(fades(json!({"trim_start_ms":120,"trim_end_ms":2400,"fade_in_ms":0,"fade_out_ms":0})),(5.0,5.0));
 assert_eq!(fades(json!({"trim_start_ms":120,"trim_end_ms":2400,"fade_in_ms":30,"fade_out_ms":2})),(30.0,2.0));
}
#[test]
fn audiobook_title_and_chapters_are_validated_and_forwarded_only_for_m4b(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let segs:Vec<_>=(0..1001).map(|_|json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}]})).collect();
 let run=|format:&str,title:serde_json::Value,chapters:serde_json::Value|prepare_request(&s,&s.enqueue("render",None,json!({"segments":segs,"format":format,"title":title,"chapters":chapters})).unwrap(),None).map(|r|r["payload"].clone());
 let ch=|i:serde_json::Value,t:&str|json!({"index":i,"title":t});let null=serde_json::Value::Null;
 let r=run("m4b",json!("  Truyện cổ tích \n"),json!([ch(json!(0)," Mở đầu "),ch(json!(1000),&"x".repeat(512))])).unwrap();
 assert_eq!((&r["title"],&r["chapters"]),(&json!("Truyện cổ tích"),&json!([{"index":0,"title":"Mở đầu"},{"index":1000,"title":"x".repeat(512)}])));
 let r=run("m4b",null.clone(),null.clone()).unwrap();assert_eq!((&r["title"],&r["chapters"]),(&null,&json!([]))); // a plain file
 assert_eq!(run("m4b",null.clone(),json!((0..1000).map(|i|ch(json!(i),"x")).collect::<Vec<_>>())).unwrap()["chapters"].as_array().unwrap().len(),1000);
 for bad in [json!("x"),json!([1]),json!([ch(json!(1001),"x")]),json!([ch(json!(-1),"x")]),json!([ch(json!(0.5),"x")]),json!([ch(json!(2),"x"),ch(json!(2),"y")]),json!([ch(json!(2),"x"),ch(json!(1),"y")]),json!([ch(json!(0),"  ")]),json!([ch(json!(0),&"ạ".repeat(171))]),json!([{"index":0}]),json!((0..1001).map(|i|ch(json!(i),"x")).collect::<Vec<_>>())]{
  assert_eq!(run("m4b",null.clone(),bad.clone()).unwrap_err(),"INVALID_CHAPTERS","{}",bad.to_string().chars().take(80).collect::<String>())}
 for bad in [json!(" "),json!(5),json!("x".repeat(513))]{assert_eq!(run("m4b",bad,null.clone()).unwrap_err(),"INVALID_CHAPTERS")}
 let r=run("m4a",json!("Sách"),json!([ch(json!(0),"x")])).unwrap();assert!(r.get("title").is_none()&&r.get("chapters").is_none());
 // chapters follow the reading order, not the subtitle times
 let mut dub=segs[0].clone();dub["dub_at_ms"]=json!(0);dub["dub_rate"]=json!(1);
 assert_eq!(prepare_request(&s,&s.enqueue("render",None,json!({"segments":[dub],"format":"m4b","timeline":true,"pad_to_ms":1})).unwrap(),None).unwrap_err(),"INVALID_FORMAT");
 // the finished file is imported as an asset under its own extension
 let m=t.path().join("book.m4b");std::fs::write(&m,b"book").unwrap();assert!(s.import_asset(&m).unwrap()["path"].as_str().unwrap().ends_with(".m4b"));
}
/// Only the native worker writes them, so a render that has one never goes to Python, which would leave them out.
#[test]
fn an_audiobook_takes_an_author_and_a_cover_that_is_there(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();let cover=s.keep_cover(b"\xFF\xD8","b.png").unwrap();
 let run=|format:&str,extra:serde_json::Value|{let mut p=json!({"segments":[{"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}]}],"format":format,"cover_path":"C:/secret.jpg"});for (n,v) in extra.as_object().unwrap(){p[n]=v.clone();}prepare_request(&s,&s.enqueue("render",None,p).unwrap(),None)};
 let native=|r:&serde_json::Value|vang::engine::native_only(r);let null=serde_json::Value::Null;
 let r=run("m4b",json!({"author":" Tô\nHoài ","cover_asset_id":cover["id"]})).unwrap();assert_eq!((&r["payload"]["author"],&r["payload"]["cover_path"],native(&r)),(&json!("Tô Hoài"),&cover["path"],true));
 for (extra,is) in [(json!({"author":"A"}),true),(json!({"cover_asset_id":cover["id"]}),true),(json!({}),false),(json!({"author":null,"cover_asset_id":null}),false)]{assert_eq!(native(&run("m4b",extra).unwrap()),is);}
 // without them, and in another format, the worker gets what it always got
 for r in [run("m4b",json!({"author":null})),run("m4a",json!({"author":"A","cover_asset_id":cover["id"]}))]{let r=r.unwrap();assert!(!native(&r)&&r["payload"].get("author").is_none()&&r["payload"].get("cover_path").is_none(),"{r}");}
 for bad in [json!(" "),json!(5),json!("x".repeat(513))]{assert_eq!(run("m4b",json!({"author":bad})).unwrap_err(),"INVALID_AUTHOR")}
 for bad in [json!("none"),json!(5),a["id"].clone()]{assert_eq!(run("m4b",json!({"cover_asset_id":bad})).unwrap_err(),"INVALID_COVER")}
 std::fs::remove_file(cover["path"].as_str().unwrap()).unwrap();assert_eq!(run("m4b",json!({"author":null,"cover_asset_id":cover["id"]})).unwrap_err(),"INVALID_COVER");assert_ne!(null,cover["id"]);
}
/// The words come from the segment, their times from the take: heard ones when the self-check has them, else estimates.
#[test]
fn a_video_carries_its_shape_its_titles_and_the_words_of_every_take(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let seg=|text:&str,take:serde_json::Value|{let mut k=json!({"id":"t1","asset_id":a["id"],"duration_ms":1200});for (n,v) in take.as_object().unwrap(){k[n]=v.clone();}json!({"text":text,"selected_take_id":"t1","takes":[{"id":"t0"},k]})};
 let run=|extra:serde_json::Value|{let mut p=json!({"segments":[seg("Xin <en>hello</en>, [nghỉ 1s]\n**bạn**.",json!({"check":{"words":[{"text":"xin","start_ms":100},{"text":"bạn","start_ms":900}]}})),seg("một hai",json!({"speech_start_ms":200,"speech_end_ms":1000,"check":{"error":"x","words":[{"text":"một","start_ms":5}]}}))],"format":"mp4"});for (n,v) in extra.as_object().unwrap(){p[n]=v.clone();}prepare_request(&s,&s.enqueue("render",None,p).unwrap(),None).map(|r|r["payload"].clone())};
 let r=run(json!({"title":" Sách ","chapters":[{"index":1,"title":"Hai"}]})).unwrap();assert_eq!((&r["video"],&r["title"],&r["chapters"][0]["title"]),(&json!("9:16"),&json!("Sách"),&json!("Hai")));
 let first:Vec<_>=r["clips"][0]["words"].as_array().unwrap().iter().map(|w|(w["text"].as_str().unwrap(),w["start_ms"].as_i64())).collect();
 assert_eq!((first[0],first[1],first[2].0,&first[3..]),(("Xin",Some(100)),(" ",None),"hello",&[(", ",None),("bạn",Some(900)),(".",None)][..]),"no tag, mark or markup is shown");
 assert_eq!((&r["clips"][1]["words"],&r["clips"][1]["speech_end_ms"]),(&json!([{"text":"một","start_ms":200},{"text":" "},{"text":"hai","start_ms":600}]),&json!(1000.0)));
 assert_eq!(run(json!({"video":"16:9"})).unwrap()["video"],"16:9");for bad in [json!("4:3"),json!(1)]{assert_eq!(run(json!({"video":bad})).unwrap_err(),"INVALID_FORMAT");}
 let r=run(json!({"format":"m4a","video":"1:1"})).unwrap();assert!(r.get("video").is_none()&&r["clips"][0].get("words").is_none());
}
#[test]
fn render_timeline_places_are_bounded_and_forwarded_only_when_asked(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let seg=|at:serde_json::Value,rate:serde_json::Value|json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}],"gap_ms":300,"dub_at_ms":at,"dub_rate":rate});
 let job=|v:serde_json::Value|s.enqueue("render",None,v).unwrap();
 let r=prepare_request(&s,&job(json!({"segments":[seg(json!(2500),json!(1.25))],"timeline":true,"pad_to_ms":4000})),None).unwrap();
 assert_eq!((&r["payload"]["clips"][0]["at_ms"],&r["payload"]["clips"][0]["rate"],&r["payload"]["pad_to_ms"],&r["payload"]["timeline"]),(&json!(2500.0),&json!(1.25),&json!(4000.0),&json!(true)));
 let plain=prepare_request(&s,&job(json!({"segments":[seg(json!(2500),json!(1.25))]})),None).unwrap();
 assert!(plain["payload"]["clips"][0].get("at_ms").is_none()&&plain["payload"]["pad_to_ms"].is_null());
 let raw=t.path().join("raw.wav");std::fs::write(&raw,b"RIFF1111WAVE").unwrap();let ra=s.import_asset(&raw).unwrap();
 let sped=|speed:serde_json::Value|json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"],"raw_asset_id":ra["id"],"speed":speed}],"gap_ms":0,"dub_at_ms":0,"dub_rate":1.5});
 let r=prepare_request(&s,&job(json!({"segments":[sped(json!(1.25))],"timeline":true,"pad_to_ms":0})),None).unwrap();
 assert_eq!((&r["payload"]["clips"][0]["raw_path"],&r["payload"]["clips"][0]["speed"]),(&ra["path"],&json!(1.25)));
 std::fs::remove_file(ra["path"].as_str().unwrap()).unwrap();let gone=prepare_request(&s,&job(json!({"segments":[sped(json!(1.25))],"timeline":true,"pad_to_ms":0})),None).unwrap();assert!(gone["payload"]["clips"][0].get("raw_path").is_none()); // a lost file: stretched twice as before
 for (v,timeline) in [(json!(1.25),false),(json!(5.0),true)]{let r=prepare_request(&s,&job(json!({"segments":[sped(v)],"timeline":timeline,"pad_to_ms":0})),None).unwrap();assert!(r["payload"]["clips"][0].get("raw_path").is_none());}
 for (at,rate,pad) in [(json!(-1),json!(1.0),json!(0)),(json!(0),json!(0.5),json!(0)),(json!(0),json!(3.0),json!(0)),(json!(null),json!(1.0),json!(0)),(json!(0),json!(1.0),json!(null))]{
  assert_eq!(prepare_request(&s,&job(json!({"segments":[seg(at,rate)],"timeline":true,"pad_to_ms":pad})),None).unwrap_err(),"INVALID_TIMELINE");
 }
}
#[test]
fn render_background_is_forwarded_only_with_the_timeline_and_an_existing_asset(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("take.wav");std::fs::write(&p,b"RIFF0000WAVE").unwrap();let a=s.import_asset(&p).unwrap();
 let stem=t.path().join("nền.flac");std::fs::write(&stem,b"fLaC").unwrap();let b=s.import_asset(&stem).unwrap();
 let seg=json!({"selected_take_id":"t1","takes":[{"id":"t1","asset_id":a["id"]}],"gap_ms":0,"dub_at_ms":0,"dub_rate":1});
 let job=|v:serde_json::Value|prepare_request(&s,&s.enqueue("render",None,v).unwrap(),None);
 let r=job(json!({"segments":[seg],"timeline":true,"pad_to_ms":1000,"background_asset_id":b["id"],"background_path":"C:/secret"})).unwrap();
 assert_eq!(r["payload"]["background_path"],b["path"]);
 assert!(job(json!({"segments":[seg],"timeline":true,"pad_to_ms":1000})).unwrap()["payload"]["background_path"].is_null());
 assert!(job(json!({"segments":[seg],"background_path":"C:/secret"})).unwrap()["payload"]["background_path"].is_null()); // a payload path is never used
 for v in [json!({"segments":[seg],"background_asset_id":b["id"]}),json!({"segments":[seg],"timeline":true,"pad_to_ms":1000,"background_asset_id":"missing"}),json!({"segments":[seg],"timeline":true,"pad_to_ms":1000,"background_asset_id":7})]{
  assert_eq!(job(v).unwrap_err(),"INVALID_BACKGROUND");
 }
}
#[test]
fn separate_resolves_the_asset_and_the_htdemucs_model_and_never_trusts_payload_paths(){
 let t=tempfile::tempdir().unwrap();let s=Store::open(t.path()).unwrap();
 let p=t.path().join("song.mp4");std::fs::write(&p,b"media").unwrap();let a=s.import_asset(&p).unwrap();
 let j=s.enqueue("separate",None,json!({"asset_id":a["id"],"input_path":"C:/secret","model_path":"C:/x","output_name":"../x.flac"})).unwrap();
 let r=prepare_request(&s,&j,Some(std::path::Path::new("C:/rt/ffmpeg.exe"))).unwrap();
 assert_eq!((&r["operation"],&r["payload"]["input_path"],&r["payload"]["ffmpeg_path"]),(&json!("separate"),&a["path"],&json!("C:/rt/ffmpeg.exe")));
 assert_eq!(r["payload"]["model_path"],json!(t.path().join("models").join("htdemucs")));
 assert_eq!(r["payload"]["output_name"],json!(format!("{}.flac",j["id"].as_str().unwrap())));
 assert_eq!(prepare_request(&s,&s.enqueue("separate",None,json!({})).unwrap(),None).unwrap_err(),"INVALID_PAYLOAD: asset_id");
 // The Model page can download it.
 assert!(prepare_request(&s,&s.enqueue("model_download",None,json!({"model_id":"htdemucs"})).unwrap(),None).is_ok());
 assert_eq!(vang::model_description("separation"),"Tách giọng nói khỏi nhạc nền • CPU PyTorch • local");
}
#[test]
fn recordings_an_older_version_left_in_the_temp_folder_are_removed(){
 let t=tempfile::tempdir().unwrap();let (rust,python)=("vang-diarize-0123456789abcdef0123456789abcdef","vang-diarize-a1_bc2de");
 let make=|dir:&str,files:&[&str]|{std::fs::create_dir(t.path().join(dir)).unwrap();for f in files{std::fs::write(t.path().join(dir).join(f),b"x").unwrap();}};
 let left=||{let mut v:Vec<_>=std::fs::read_dir(t.path()).unwrap().map(|e|e.unwrap().file_name().into_string().unwrap()).collect();v.sort();v};
 make(rust,&["audio.npy","pieces.json","words.json"]);make(python,&["audio.npy","turns.json"]);
 // Not ours: another name, or something else inside.
 let others=["vang-diarize-00000000000000000000000000000000","vang-diarize-model-77","vang-diarize-test-1","vang-diarized"];make(others[0],&["audio.npy","mine.txt"]);for o in &others[1..]{make(o,&["audio.npy"]);}
 for f in ["clone-trim-0f8fad5b-d9cb-469f-a165-70867728950e.wav","clone-trim-a1_bc2de.wav"]{std::fs::write(t.path().join(f),b"x").unwrap();}
 let mine="clone-trim-my voice.wav";std::fs::write(t.path().join(mine),b"x").unwrap();
 vang::runtime::remove_old_hearings(t.path(),Duration::from_secs(3600));assert_eq!(left().len(),9,"a new one may be in use");
 vang::runtime::remove_old_hearings(t.path(),Duration::ZERO);assert_eq!(left(),[&[mine],&others[..]].concat());
 vang::runtime::remove_old_hearings(&t.path().join("missing"),Duration::ZERO);
}
#[test]
fn a_separation_or_a_render_leaves_only_its_log_in_the_job_folder(){
 let t=tempfile::tempdir().unwrap();std::fs::create_dir(t.path().join("render-1")).unwrap();for f in ["job.flac","job.partial.FLAC","x.partial.mp4","render-1/voice.m4a","worker.log"]{std::fs::write(t.path().join(f),b"x").unwrap();}
 vang::runtime::remove_partials(t.path());
 assert_eq!(std::fs::read_dir(t.path()).unwrap().map(|e|e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>(),["worker.log"]);
 vang::runtime::remove_partials(&t.path().join("missing")); // a job that never started has no folder
}
#[cfg(windows)]
#[test]
fn status_reports_the_installed_memory(){
 let t=tempfile::tempdir().unwrap();let status=vang::runtime::Runtime::new(t.path().join("none"),t.path().join("none")).status();
 assert!(status["total_memory_mb"].as_u64().unwrap()>1000);
}
