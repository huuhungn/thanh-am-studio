//! Engine routing and fallback against fake workers. This test binary is its own fake: it is copied to `python.exe` and
//! `vang-worker.exe`, and when it starts under one of those names it plays a worker from the `script.json` beside it
//! (so the file is built with `harness = false` and runs its tests from `main`).
use serde_json::{json,Value};
use std::{fs,io::{BufRead,Write},path::{Path,PathBuf},sync::Arc,thread,time::Duration};
use vang::{engine,runtime::Runtime,store::Store};

// ---- the fake worker -------------------------------------------------------------------------------------------------------------
fn emit(id:&Value,mut e:Value){e["protocol"]=json!(1);e["id"]=id.clone();println!("{e}");let _=std::io::stdout().flush();}
fn fake_worker(exe:&Path){
 let args:Vec<String>=std::env::args().collect();
 if let Some(i)=args.iter().position(|a|a=="--grandchild"){fs::write(&args[i+1],std::process::id().to_string()).unwrap();thread::sleep(Duration::from_secs(600));return}
 let role=if exe.file_stem().unwrap()=="python"{"python"}else{"rust"};
 let mut line=String::new();std::io::stdin().lock().read_line(&mut line).unwrap();let req:Value=serde_json::from_str(&line).unwrap();
 let dir=exe.parent().unwrap();let id=req["id"].clone();let out=PathBuf::from(req["output_dir"].as_str().unwrap());
 let items:Vec<Value>=req["payload"]["items"].as_array().cloned().unwrap_or_default();
 let call=json!({"role":role,"operation":req["operation"],"outputs":items.iter().map(|i|i["output_name"].clone()).collect::<Vec<_>>(),"diarize":req["payload"]["diarize_model_path"].is_string(),"recordings":if req["operation"]=="voice_fit"{&req["payload"]["recordings"]}else{&req["payload"]["reference_paths"]}});
 let mut calls=fs::OpenOptions::new().create(true).append(true).open(dir.join("calls.jsonl")).unwrap();writeln!(calls,"{call}").unwrap();
 let script:Value=serde_json::from_str(&fs::read_to_string(dir.join("script.json")).unwrap()).unwrap();
 for a in script.as_array().unwrap(){
  match a["do"].as_str().unwrap(){
   "progress"=>emit(&id,json!({"event":"progress","progress":a["value"],"message":"working"})),
   "item"=>{let i=a["index"].as_u64().unwrap() as usize;
    if a["error"].is_object(){emit(&id,json!({"event":"item","index":i,"error":a["error"]}))}
    else{let f=out.join(items[i]["output_name"].as_str().unwrap());fs::write(&f,role).unwrap();emit(&id,json!({"event":"item","index":i,"result":{"path":f,"duration_ms":10,"sample_rate":48000}}))}},
   "result"=>emit(&id,json!({"event":"result","result":a["result"]})),
   "voice"=>{let f=out.join(req["payload"]["output_name"].as_str().unwrap());fs::write(&f,[7u8;80]).unwrap();let rows:Vec<Value>=req["payload"]["recordings"].as_array().unwrap().iter().enumerate().map(|(i,r)|json!({"id":r["id"],"used":i!=1,"why":if i==1{json!("other")}else{Value::Null}})).collect();emit(&id,json!({"event":"result","result":{"path":f,"recordings":rows}}))},
   "error"=>{let mut e=json!({"event":"error","code":a["code"],"message":a["message"]});if a["index"].is_number(){e["index"]=a["index"].clone();}emit(&id,e)},
   "exit"=>{let _=std::io::stdout().flush();std::process::exit(a["code"].as_i64().unwrap() as i32)},
   // Left running on purpose: a cancel must kill it through the job object.
   #[allow(clippy::zombie_processes)] "grandchild"=>{let pidfile=a["pidfile"].as_str().unwrap();std::process::Command::new(exe).arg("--grandchild").arg(pidfile).spawn().unwrap();while !Path::new(pidfile).exists(){thread::sleep(Duration::from_millis(20))}},
   "sleep"=>thread::sleep(Duration::from_millis(a["ms"].as_u64().unwrap())),
   other=>panic!("unknown action {other}")}}
}

// ---- the harness -----------------------------------------------------------------------------------------------------------------
struct Env{dir:tempfile::TempDir,rt:Arc<Runtime>,store:Store}
fn setup(rust:Value,python:Value)->Env{
 let dir=tempfile::tempdir().unwrap();let res=dir.path().join("res");
 for (sub,exe,script) in [("runtime/python","python.exe",python),("worker","vang-worker.exe",rust)]{let d=res.join(sub);fs::create_dir_all(&d).unwrap();fs::copy(std::env::current_exe().unwrap(),d.join(exe)).unwrap();fs::write(d.join("script.json"),script.to_string()).unwrap();}
 fs::write(res.join("worker/main.py"),"").unwrap();
 let store=Store::open(&dir.path().join("data")).unwrap();
 let rt=Arc::new(Runtime::new(res.clone(),res).with_rust_ops(&["tts","stt","render","download","clone_preview"]));
 Env{dir,rt,store}
}
impl Env{
 fn log(&self)->Vec<Value>{fs::read_to_string(self.store.root.join("worker-fallbacks.jsonl")).unwrap_or_default().lines().map(|l|serde_json::from_str(l).unwrap()).collect()}
 fn calls(&self,role:&str)->Vec<Value>{let f=self.dir.path().join("res").join(if role=="python"{"runtime/python"}else{"worker"}).join("calls.jsonl");fs::read_to_string(f).unwrap_or_default().lines().map(|l|serde_json::from_str(l).unwrap()).collect()}
 fn download(&self)->(Value,Result<(),String>){let j=self.store.enqueue("model_download",None,json!({"model_id":"whisper-small"})).unwrap();let job=self.store.claim_next().unwrap().unwrap();let r=self.rt.execute(&self.store,&[job]);let id=j["id"].as_str().unwrap();if let Err(e)=&r{self.store.fail(id,e).unwrap()} // the queue loop does this for an Err
  (self.store.job(id).unwrap(),r)}
 fn tts(&self,n:usize)->(Vec<Value>,Result<(),String>){
  let ids:Vec<String>=(0..n).map(|i|self.store.enqueue("tts",None,json!({"text":format!("câu {i}")})).unwrap()["id"].as_str().unwrap().to_string()).collect();
  let first=self.store.claim_next().unwrap().unwrap();let mut jobs=vec![first];jobs.extend(self.store.claim_queued("tts",31).unwrap());
  let r=self.rt.execute(&self.store,&jobs);(ids.iter().map(|i|self.store.job(i).unwrap()).collect(),r)}
 fn stt(&self)->(Value,Result<(),String>){
  let wav=self.dir.path().join("in.wav");fs::write(&wav,b"RIFF0000WAVE").unwrap();let a=self.store.import_asset(&wav).unwrap();
  let j=self.store.enqueue("stt",None,json!({"asset_id":a["id"],"model_id":"whisper-small","language":"vi","diarize":true})).unwrap();
  let job=self.store.claim_next().unwrap().unwrap();let r=self.rt.execute(&self.store,&[job]);let id=j["id"].as_str().unwrap();if let Err(e)=&r{self.store.fail(id,e).unwrap()} // as the queue loop
  (self.store.job(id).unwrap(),r)}
}
fn read(e:&Env,n:usize,stopped:&dyn Fn()->bool)->(Vec<String>,Result<(),String>){
 let model=e.store.root.join("models/vieneu-v3");fs::create_dir_all(&model).unwrap();fs::write(model.join("installed.json"),"{}").unwrap();
 let texts:Vec<String>=(0..n).map(|i|format!("câu {i}")).collect();let mut heard=Vec::new();
 let r=e.rt.speak(&e.store,&texts,None,stopped,&mut|wav|heard.push(String::from_utf8(wav).unwrap()));
 // Whatever happened, the audio is gone and neither the database nor the assets know about it.
 assert_eq!(fs::read_dir(e.store.root.join("jobs")).unwrap().count(),0);assert!(e.store.list_jobs().unwrap().is_empty());assert_eq!(fs::read_dir(e.store.root.join("assets")).unwrap().count(),0);
 (heard,r)}
fn a_reading_arrives_in_order_and_leaves_nothing_behind(){
 let e=setup(json!([item(0),item(1),item(2),ok(json!({}))]),json!([]));
 let (heard,r)=read(&e,3,&||false);r.unwrap();assert_eq!(heard,["rust";3]);assert!(e.calls("python").is_empty());
}
fn a_reading_the_native_worker_fails_goes_on_in_order_on_python(){
 let e=setup(json!([item(0),item_error(1,"WORKER_ERROR"),item(2),ok(json!({}))]),json!([item(0),ok(json!({}))]));
 let (heard,r)=read(&e,3,&||false);r.unwrap();assert_eq!(heard,["rust","python","rust"]);
 assert_eq!((e.log().len(),e.calls("python")[0]["outputs"].clone()),(1,json!(["1.wav"])));assert!(!e.log()[0].to_string().contains("câu"));
 let e=setup(json!([item(0),{"do":"exit","code":101}]),json!([item(0),item(1),ok(json!({}))]));
 let (heard,r)=read(&e,3,&||false);r.unwrap();assert_eq!(heard,["rust","python","python"]);
}
fn a_reading_skips_what_has_no_words_and_says_why_when_nothing_has(){
 let e=setup(json!([item_error(0,"INVALID_TEXT"),item(1),ok(json!({}))]),json!([]));let (heard,r)=read(&e,2,&||false);r.unwrap();assert_eq!(heard,["","rust"]);
 let e=setup(json!([item_error(0,"INVALID_TEXT"),ok(json!({}))]),json!([]));assert!(read(&e,1,&||false).1.unwrap_err().starts_with("INVALID_TEXT"));
 let e=setup(json!([{"do":"error","code":"INVALID_MODEL","message":"x"},{"do":"exit","code":1}]),json!([]));assert!(read(&e,1,&||false).1.unwrap_err().starts_with("INVALID_MODEL"));assert!(e.calls("python").is_empty());
}
fn a_stopped_reading_ends_its_worker_and_a_missing_voice_is_named(){
 let e=setup(json!([item(0),{"do":"sleep","ms":60000}]),json!([]));let start=std::time::Instant::now();
 let (heard,r)=read(&e,2,&||start.elapsed()>Duration::from_millis(1500));assert_eq!((heard.len(),r.unwrap_err().as_str()),(1,"CANCELLED"));assert!(start.elapsed()<Duration::from_secs(20));
 let e=setup(json!([]),json!([]));assert_eq!(e.rt.speak(&e.store,&["a".into()],None,&||false,&mut|_|{}).unwrap_err(),"MODEL_MISSING");
}
fn item(i:usize)->Value{json!({"do":"item","index":i})}
fn item_error(i:usize,code:&str)->Value{json!({"do":"item","index":i,"error":{"code":code,"message":"x"}})}
fn ok(v:Value)->Value{json!({"do":"result","result":v})}
fn took(job:&Value)->String{fs::read_to_string(job["result"]["path"].as_str().unwrap()).unwrap()}

// ---- the cases -------------------------------------------------------------------------------------------------------------------
fn every_eligible_exit_code_reruns_on_python_and_is_logged(){
 for code in [0xC0000135u32,0xC0000005,0xC000001D,0xC0000409,0xC00000FD,101]{
  let e=setup(json!([{"do":"exit","code":code as i32}]),json!([ok(json!({"done":1}))]));
  let (job,r)=e.download();r.unwrap();
  assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool()),(Some("succeeded"),Some("python"),Some(true)),"exit {code:#x}");
  let log=e.log();assert_eq!(log.len(),1,"exit {code:#x}");assert_eq!((log[0]["operation"].as_str(),log[0]["action"].as_str(),log[0]["exit"].as_i64()),(Some("download"),Some("rerun"),Some(code as i32 as i64)));
  assert_eq!(engine::fallback_count(&e.store.root),1);
 }
}
fn an_out_of_memory_exit_is_not_eligible(){
 let e=setup(json!([{"do":"exit","code":0xC0000017u32 as i32}]),json!([ok(json!({"done":1}))]));
 let (job,r)=e.download();r.unwrap_err();assert_eq!(job["status"],"failed");assert!(job["error"].as_str().unwrap().starts_with("WORKER_EXIT"));
 assert!(e.log().is_empty()&&e.calls("python").is_empty());
}
fn a_crash_after_the_result_keeps_the_job_succeeded_and_is_logged(){
 let e=setup(json!([ok(json!({"done":1})),{"do":"exit","code":0xC0000005u32 as i32}]),json!([ok(json!({"done":2}))]));
 let (job,r)=e.download();r.unwrap();
 assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool(),job["result"]["done"].as_i64()),(Some("succeeded"),Some("rust"),Some(false),Some(1)));
 let log=e.log();assert_eq!((log.len(),log[0]["action"].as_str(),log[0]["code"].as_str()),(1,Some("exit_after_result"),Some("EXIT_AFTER_RESULT")));
 assert_eq!(engine::fallback_count(&e.store.root),0);assert!(e.calls("python").is_empty());
}
fn a_panic_on_item_two_of_three_keeps_item_one_and_reruns_the_rest_on_python(){
 let e=setup(json!([{"do":"item","index":0},{"do":"error","code":"RUST_PANIC","message":"boom","index":1},{"do":"exit","code":1}]),
  json!([{"do":"item","index":0},{"do":"item","index":1},ok(json!({"count":2}))]));
 let (jobs,r)=e.tts(3);r.unwrap();
 assert!(jobs.iter().all(|j|j["status"]=="succeeded"),"{jobs:?}");
 assert_eq!((jobs[0]["result"]["engine"].as_str(),jobs[0]["result"]["fallback"].as_bool(),took(&jobs[0]).as_str()),(Some("rust"),Some(false),"rust"));
 for j in &jobs[1..]{assert_eq!((j["result"]["engine"].as_str(),j["result"]["fallback"].as_bool(),took(j).as_str()),(Some("python"),Some(true),"python"));}
 let python=e.calls("python");assert_eq!(python.len(),1);
 assert_eq!(python[0]["outputs"],json!([format!("{}.wav",jobs[1]["id"].as_str().unwrap()),format!("{}.wav",jobs[2]["id"].as_str().unwrap())]));
 let log=e.log();assert_eq!((log.len(),log[0]["code"].as_str(),log[0]["operation"].as_str()),(1,Some("RUST_PANIC"),Some("tts")));
}
fn an_imported_take_leaves_no_second_copy_in_its_job_folder(){
 let e=setup(json!([{"do":"item","index":0},{"do":"item","index":1},ok(json!({"count":2}))]),json!([]));
 let (jobs,r)=e.tts(2);r.unwrap();
 for j in &jobs{
  assert_eq!(fs::read_to_string(j["result"]["path"].as_str().unwrap()).unwrap(),"rust","the take is the asset");
  let left:Vec<_>=fs::read_dir(e.store.root.join("jobs").join(j["id"].as_str().unwrap())).into_iter().flatten().flatten().map(|f|f.file_name()).filter(|n|n!="worker.log").collect();assert!(left.is_empty(),"{left:?}");
 }
 // What an older version left: only a file whose exact bytes are an asset goes.
 let old=e.store.root.join("jobs/old");fs::create_dir_all(&old).unwrap();
 let damaged=jobs[1]["result"]["path"].as_str().unwrap().replace(".wav",".mp3");let _=fs::write(&damaged,"rusT"); // the asset of copy.mp3, broken at the same length
 for (name,bytes) in [("copy.wav","rust"),("copy.mp3","rust"),("other.wav","not imported"),("worker.log","rust")]{fs::write(old.join(name),bytes).unwrap();}
 vang::runtime::remove_imported_copies(&e.store.root);
 assert_eq!(["copy.wav","copy.mp3","other.wav","worker.log"].map(|n|old.join(n).exists()),[false,true,true,true]);
 e.store.import_asset(&old.join("copy.mp3")).unwrap();assert_eq!(fs::read_to_string(&damaged).unwrap(),"rust","importing the good bytes again repairs the asset");
 assert!(Path::new(jobs[0]["result"]["path"].as_str().unwrap()).is_file());
}
fn a_terminal_engine_error_before_the_result_reruns_on_python(){
 for code in ["WORKER_ERROR","RUNTIME_MISSING"]{
  let e=setup(json!([{"do":"error","code":code,"message":"engine"},{"do":"exit","code":1}]),json!([ok(json!({"done":1}))]));
  let (job,r)=e.download();r.unwrap();
  assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str()),(Some("succeeded"),Some("python")),"{code}");
  let log=e.log();assert_eq!((log.len(),log[0]["code"].as_str()),(1,Some(code)));
 }
}
fn an_error_about_the_input_is_final_and_never_reruns(){
 let e=setup(json!([{"do":"error","code":"MODEL_NOT_READY","message":"Tải model trước."},{"do":"exit","code":1}]),json!([ok(json!({"done":1}))]));
 let (job,r)=e.download();r.unwrap_err();
 assert_eq!(job["status"],"failed");assert!(job["error"].as_str().unwrap().starts_with("MODEL_NOT_READY"));assert!(e.log().is_empty()&&e.calls("python").is_empty());
}
fn an_item_error_on_item_two_of_three_reruns_only_that_item_through_the_index_path(){
 let e=setup(json!([{"do":"item","index":0},{"do":"item","index":1,"error":{"code":"WORKER_ERROR","message":"engine"}},{"do":"item","index":2},ok(json!({"count":3}))]),
  json!([{"do":"item","index":0},ok(json!({"count":1}))]));
 let (jobs,r)=e.tts(3);r.unwrap();
 assert!(jobs.iter().all(|j|j["status"]=="succeeded"),"{jobs:?}");
 let engines:Vec<&str>=jobs.iter().map(|j|j["result"]["engine"].as_str().unwrap()).collect();assert_eq!(engines,["rust","python","rust"]);
 assert_eq!(jobs.iter().map(|j|j["result"]["fallback"].as_bool().unwrap()).collect::<Vec<_>>(),[false,true,false]);
 assert_eq!(e.calls("python")[0]["outputs"],json!([format!("{}.wav",jobs[1]["id"].as_str().unwrap())]));
 let log=e.log();assert_eq!((log.len(),log[0]["code"].as_str(),log[0]["action"].as_str()),(1,Some("WORKER_ERROR"),Some("rerun")));
}
fn an_invalid_text_item_does_not_rerun(){
 let e=setup(json!([{"do":"item","index":0},{"do":"item","index":1,"error":{"code":"INVALID_TEXT","message":"Văn bản trống."}},ok(json!({"count":2}))]),json!([{"do":"item","index":0},ok(json!({"count":1}))]));
 let (jobs,r)=e.tts(2);r.unwrap();
 assert_eq!((jobs[0]["status"].as_str(),jobs[1]["status"].as_str()),(Some("succeeded"),Some("failed")));assert!(jobs[1]["error"].as_str().unwrap().starts_with("INVALID_TEXT"));
 assert!(e.log().is_empty()&&e.calls("python").is_empty());
}
fn a_first_job_that_cannot_be_prepared_fails_alone(){
 let e=setup(json!([{"do":"item","index":0},{"do":"item","index":1},ok(json!({"count":2}))]),json!([]));
 let ids:Vec<String>=["","câu 1","câu 2"].iter().map(|t|e.store.enqueue("tts",None,json!({"text":t})).unwrap()["id"].as_str().unwrap().to_string()).collect();
 let mut jobs=vec![e.store.claim_next().unwrap().unwrap()];jobs.extend(e.store.claim_queued("tts",31).unwrap());assert_eq!(jobs[0]["id"],ids[0].as_str());
 e.rt.execute(&e.store,&jobs).unwrap();
 let done:Vec<Value>=ids.iter().map(|i|e.store.job(i).unwrap()).collect();
 assert_eq!(done.iter().map(|j|j["status"].as_str().unwrap()).collect::<Vec<_>>(),["failed","succeeded","succeeded"]);
 assert_eq!(done[0]["error"],"INVALID_PAYLOAD: text");assert_eq!(e.calls("rust")[0]["outputs"],json!([format!("{}.wav",ids[1]),format!("{}.wav",ids[2])]));
}
fn a_failed_diarization_process_reruns_the_whole_transcription_on_python(){
 let seg=json!([{"start":0.0,"end":1.0,"text":"xin chào"}]);
 let e=setup(json!([ok(json!({"segments":seg,"diarize_error_code":"DIARIZE_PROCESS","diarize_error":"spawn failed"}))]),json!([ok(json!({"segments":seg}))]));
 let (job,r)=e.stt();r.unwrap();
 assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool()),(Some("succeeded"),Some("python"),Some(true)));
 assert!(e.calls("python")[0]["diarize"].as_bool().unwrap());let log=e.log();assert_eq!((log.len(),log[0]["code"].as_str()),(1,Some("DIARIZE_PROCESS")));
}
fn a_model_check_failure_keeps_the_transcript_without_speakers(){
 for code in ["MODEL_NOT_READY","MODEL_CHECKSUM"]{
  let seg=json!([{"start":0.0,"end":1.0,"text":"xin chào"}]);
  let e=setup(json!([ok(json!({"segments":seg,"diarize_error_code":code,"diarize_error":"Chưa có model."}))]),json!([ok(json!({"segments":seg}))]));
  let (job,r)=e.stt();r.unwrap();
  assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool(),job["result"]["diarize_error"].as_str()),(Some("succeeded"),Some("rust"),Some(false),Some("Chưa có model.")),"{code}");
  assert_eq!(job["result"]["transcript"].as_array().unwrap().len(),1);assert!(e.log().is_empty()&&e.calls("python").is_empty());
 }
}
fn an_undecodable_transcription_input_is_final_while_a_worker_error_reruns_on_python(){
 let seg=json!([{"start":0.0,"end":1.0,"text":"xin chào"}]);
 let e=setup(json!([{"do":"error","code":"INVALID_MEDIA","message":"The file has no decodable audio."},{"do":"exit","code":1}]),json!([ok(json!({"segments":seg}))]));
 let (job,r)=e.stt();r.unwrap_err();
 assert_eq!(job["status"],"failed");assert!(job["error"].as_str().unwrap().starts_with("INVALID_MEDIA"));assert!(e.log().is_empty()&&e.calls("python").is_empty());
 let e=setup(json!([{"do":"error","code":"WORKER_ERROR","message":"RuntimeError: engine"},{"do":"exit","code":1}]),json!([ok(json!({"segments":seg}))]));
 let (job,r)=e.stt();r.unwrap();
 assert_eq!((job["status"].as_str(),job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool()),(Some("succeeded"),Some("python"),Some(true)));
 let log=e.log();assert_eq!((log.len(),log[0]["code"].as_str(),log[0]["operation"].as_str()),(1,Some("WORKER_ERROR"),Some("stt")));
}
fn the_user_can_pin_an_operation_to_python_and_the_change_is_logged(){
 let e=setup(json!([ok(json!({"done":"rust"}))]),json!([ok(json!({"done":"python"}))]));
 e.store.save_settings(json!({"dictionary":{},"worker_engines":{"download":"python"}})).unwrap();
 let (job,r)=e.download();r.unwrap();assert_eq!((job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool()),(Some("python"),Some(false)));assert!(e.calls("rust").is_empty());
 let changes=fs::read_to_string(e.store.root.join("worker-engine-changes.jsonl")).unwrap();let c:Value=serde_json::from_str(changes.lines().next().unwrap()).unwrap();
 assert_eq!((c["operation"].as_str(),c["from"].as_str(),c["to"].as_str()),(Some("download"),Some("auto"),Some("python")));
 // a dictionary-only save keeps the choice; an unknown value or operation is refused
 e.store.save_settings(json!({"dictionary":{"a":"b"}})).unwrap();assert_eq!(e.store.settings().unwrap()["worker_engines"]["download"],"python");
 assert!(e.store.save_settings(json!({"dictionary":{},"worker_engines":{"download":"rust"}})).is_err());assert!(e.store.save_settings(json!({"dictionary":{},"worker_engines":{"nope":"auto"}})).is_err());
}
fn the_separation_runtime_download_stays_on_python(){
 let e=setup(json!([ok(json!({"done":"rust"}))]),json!([ok(json!({"done":"python"}))]));
 let j=e.store.enqueue("model_download",None,json!({"model_id":"separation-runtime"})).unwrap();let job=e.store.claim_next().unwrap().unwrap();e.rt.execute(&e.store,&[job]).unwrap();
 let job=e.store.job(j["id"].as_str().unwrap()).unwrap();assert_eq!((job["result"]["engine"].as_str(),job["result"]["fallback"].as_bool()),(Some("python"),Some(false)));assert!(e.calls("rust").is_empty());
}
fn a_separation_with_a_missing_pack_file_fails_at_job_start_without_running_python(){
 use sha2::{Digest,Sha256};
 let e=setup(json!([]),json!([ok(json!({"done":"python"}))]));
 let wav=e.dir.path().join("in.wav");fs::write(&wav,b"RIFF0000WAVE").unwrap();let a=e.store.import_asset(&wav).unwrap();
 let separate=||{e.store.enqueue("separate",None,json!({"asset_id":a["id"]})).unwrap();let job=e.store.claim_next().unwrap().unwrap();e.rt.execute(&e.store,&[job]).unwrap_err()};
 assert_eq!(separate(),vang::pack::NOT_READY);
 // Installed at the pinned revision, so the Model page shows it, but a file of its manifest is gone.
 let models=e.dir.path().join("res/worker/models.json");fs::write(&models,json!({"models":[{"id":"separation-runtime","revision":"r1"}]}).to_string()).unwrap();
 let d=e.store.root.join("models/separation-runtime");fs::create_dir_all(&d).unwrap();let manifest="00  2  gone.pyd\n";fs::write(d.join("MANIFEST.sha256"),manifest).unwrap();
 let sha:String=Sha256::digest(manifest).iter().map(|b|format!("{b:02x}")).collect();
 fs::write(d.join("installed.json"),json!({"model_id":"separation-runtime","revision":"r1","manifest_sha256":sha}).to_string()).unwrap();
 assert!(vang::pack::installed(&e.store.root,&models));
 let err=separate();assert!(err.starts_with("MODEL_CHECKSUM")&&err.contains("gone.pyd"),"{err}");
 assert!(e.calls("python").is_empty());
}
fn cloned_voices_route_by_reference_format_and_take_checks_run_natively(){
 let routed=|kind:&str,ext:&str,payloads:Vec<Value>,engine:&str|{
  let n=if kind=="tts"{payloads.len()}else{0};let mut script:Vec<Value>=(0..n).map(|i|json!({"do":"item","index":i})).collect();script.push(ok(json!({"count":n})));
  let e=setup(json!(script),json!(script));
  let r=e.dir.path().join(format!("ref.{ext}"));fs::write(&r,b"RIFF0000WAVE").unwrap();let a=e.store.import_asset(&r).unwrap();
  let ids:Vec<String>=payloads.iter().map(|p|{let mut p=p.clone();for k in ["reference_asset_id","asset_id"]{if p[k]=="REF"{p[k]=a["id"].clone();}}e.store.enqueue(kind,None,p).unwrap()["id"].as_str().unwrap().to_string()}).collect();
  let first=e.store.claim_next().unwrap().unwrap();let mut jobs=vec![first];jobs.extend(e.store.claim_queued(kind,31).unwrap());
  let _=e.rt.execute(&e.store,&jobs);
  let other=if engine=="rust"{"python"}else{"rust"};
  assert!(e.calls(other).is_empty()&&e.log().is_empty(),"{kind} {ext} {payloads:?}");assert_eq!(e.calls(engine).len(),1,"{kind} {ext} {payloads:?}");
  if kind=="tts"{for id in &ids{let j=e.store.job(id).unwrap();assert_eq!((j["status"].as_str(),j["result"]["engine"].as_str(),j["result"]["fallback"].as_bool()),(Some("succeeded"),Some(engine),Some(false)),"{ext} {payloads:?}");}}
 };
 for ext in ["wav","flac","ogg","opus","mp3","aiff"]{
  routed("tts",ext,vec![json!({"text":"câu","reference_asset_id":"REF"})],"rust");
  routed("clone_preview",ext,vec![json!({"asset_id":"REF"})],"rust");
 }
 for ext in ["m4a","aac","mp4","webm","wma"]{
  routed("tts",ext,vec![json!({"text":"câu một"}),json!({"text":"câu hai","reference_asset_id":"REF"})],"python"); // one such item takes the batch
  routed("clone_preview",ext,vec![json!({"asset_id":"REF"})],"python");
 }
 routed("tts","wav",vec![json!({"text":"câu","reference_asset_id":"REF","check":true})],"rust");
 routed("tts","wav",vec![json!({"text":"câu một"}),json!({"text":"câu hai","check":true})],"rust");
}
fn recordings(e:&Env)->Vec<String>{let model=e.store.root.join("models/vieneu-v3");fs::create_dir_all(&model).unwrap();fs::write(model.join("installed.json"),"{}").unwrap();
 (0..3).map(|i|{let f=e.dir.path().join(format!("{i}.wav"));fs::write(&f,format!("RIFF{i}")).unwrap();e.store.import_asset(&f).unwrap()["id"].as_str().unwrap().to_string()}).collect()}
fn recordings_are_compared_natively_without_a_job_or_a_file_left(){
 let said=json!({"recordings":[{"odd":false,"error":null},{"odd":true,"error":null},{"odd":false,"error":null}],"best":2});
 let e=setup(json!([ok(said.clone())]),json!([]));let ids=recordings(&e);
 assert_eq!(e.rt.match_recordings(&e.store,&ids).unwrap(),said);
 let paths:Vec<Value>=ids.iter().map(|i|e.store.asset(i).unwrap()["path"].clone()).collect();let calls=e.calls("rust");assert_eq!((calls.len(),&calls[0]["operation"],&calls[0]["recordings"]),(1,&json!("voice_match"),&json!(paths)));
 assert!(e.store.list_jobs().unwrap().is_empty());assert_eq!(fs::read_dir(e.store.root.join("jobs")).unwrap().count(),0);
 for (bad,why) in [(vec![ids[0].clone();21],"INVALID_VOICE"),(vec!["nobody".to_string()],"ASSET_NOT_FOUND")]{assert!(e.rt.match_recordings(&e.store,&bad).unwrap_err().starts_with(why));}
 // An engine failure is an answer, not a reason to ask Python, which cannot compare.
 let e=setup(json!([{"do":"error","code":"WORKER_ERROR","message":"x"}]),json!([]));let ids=recordings(&e);assert_eq!(e.rt.match_recordings(&e.store,&ids).unwrap_err(),"WORKER_ERROR: x");assert!(e.calls("python").is_empty());
 fs::remove_dir_all(e.store.root.join("models/vieneu-v3")).unwrap();assert_eq!(e.rt.match_recordings(&e.store,&ids).unwrap_err(),"MODEL_MISSING");
}
fn a_job_makes_one_voice_of_all_recordings_natively_and_leaves_no_trace_of_them(){
 let e=setup(json!([{"do":"progress","value":0.5},{"do":"voice"}]),json!([]));let ids=recordings(&e);let voice=||e.store.list_voices().unwrap()[0].clone();
 e.store.save_voice(json!({"id":"v","name":"v","kind":"reference","reference_asset_id":ids[0],"more_asset_ids":ids[1..],"consent":true})).unwrap();
 // Python chosen for reading does not matter: it cannot make one.
 e.store.save_settings(json!({"dictionary":{},"worker_engines":{"tts":"python"}})).unwrap();
 let fit=||{let j=e.store.enqueue("voice_fit",None,json!({"voice_id":"v","name":"v"})).unwrap();assert!(e.rt.run_next(&e.store).unwrap());e.store.job(j["id"].as_str().unwrap()).unwrap()};
 let j=fit();assert_eq!((&j["status"],&j["error"]),(&json!("succeeded"),&Value::Null));assert_eq!(e.calls("rust").len(),1);
 assert_eq!(voice()["fitted"]["from"],json!([ids[0],ids[2]]));assert_eq!(voice()["fitted"]["data"],"07".repeat(80));assert_eq!(voice()["fitted"]["recordings"][1],json!({"id":ids[1],"used":false,"why":"other"}));
 // The finished job does not hold the recordings back when the voice is deleted.
 assert!(!j.to_string().contains(&ids[0]));let paths:Vec<PathBuf>=ids.iter().map(|i|PathBuf::from(e.store.asset(i).unwrap()["path"].as_str().unwrap())).collect();
 e.store.delete_voice("v").unwrap();assert!(paths.iter().all(|p|!p.exists()));
 // A worker that fails changes nothing and is not asked again on Python.
 let e=setup(json!([{"do":"error","code":"INVALID_AUDIO","message":"x"}]),json!([]));let ids=recordings(&e);
 e.store.save_voice(json!({"id":"v","name":"v","kind":"reference","reference_asset_id":ids[0],"more_asset_ids":ids[1..],"consent":true})).unwrap();
 e.store.enqueue("voice_fit",None,json!({"voice_id":"v"})).unwrap();e.rt.run_next(&e.store).unwrap();assert_eq!(e.store.list_jobs().unwrap()[0]["error"],"INVALID_AUDIO: x");assert_eq!((&e.store.list_voices().unwrap()[0]["fitted"],e.calls("python").len()),(&Value::Null,0));
}
fn a_newer_comparison_ends_the_older_one(){
 let e=setup(json!([{"do":"sleep","ms":3000},ok(json!({"best":0}))]),json!([]));let ids=recordings(&e);
 thread::scope(|t|{let older=t.spawn(||e.rt.match_recordings(&e.store,&ids));while e.calls("rust").is_empty(){thread::sleep(Duration::from_millis(20))}
  assert_eq!(e.rt.match_recordings(&e.store,&ids[..2]).unwrap()["best"],0);assert_eq!(older.join().unwrap().unwrap_err(),"CANCELLED");});
 // An empty list only ends the running one.
 let e=setup(json!([{"do":"sleep","ms":3000},ok(json!({"best":0}))]),json!([]));let ids=recordings(&e);
 thread::scope(|t|{let older=t.spawn(||e.rt.match_recordings(&e.store,&ids));while e.calls("rust").is_empty(){thread::sleep(Duration::from_millis(20))}
  assert_eq!(e.rt.match_recordings(&e.store,&[]).unwrap(),Value::Null);assert_eq!(older.join().unwrap().unwrap_err(),"CANCELLED");});
 assert_eq!(fs::read_dir(e.store.root.join("jobs")).unwrap().count(),0);
}
fn the_release_routes_stt_with_speakers_to_the_native_worker(){
 assert!(engine::RUST_OPS.contains(&"stt"));
 for payload in [json!({"language":"vi"}),json!({"language":"auto","diarize_model_path":"d","num_speakers":2})]{assert!(engine::native_can_run(&json!({"operation":"stt","payload":payload})),"{payload}")}
}
fn status_reports_the_native_worker(){
 let e=setup(json!([]),json!([]));let s=e.rt.status();assert_eq!(s["native_worker_ready"],true);assert!(s["native_worker_path"].as_str().unwrap().ends_with("vang-worker.exe"));
 let bare=Runtime::new(e.dir.path().join("none"),e.dir.path().join("none"));assert_eq!((bare.status()["native_worker_ready"].as_bool(),bare.status()["native_worker_path"].is_null()),(Some(false),true));
}
fn diagnostics_hold_the_settings_and_both_logs(){
 let e=setup(json!([{"do":"exit","code":101}]),json!([ok(json!({"done":1}))]));e.download().1.unwrap();
 e.store.save_settings(json!({"dictionary":{},"worker_engines":{"render":"python"}})).unwrap();
 assert!(engine::diagnostics(&e.store.root,&e.store.settings().unwrap()).ends_with("== startup-errors.log ==\n(empty)\n"));
 fs::write(e.store.root.join(engine::STARTUP_LOG),"2026-11-21T08:00:00+07:00 1.0.20 panicked at src\\lib.rs:1:1: Failed to setup app\n").unwrap();
 let t=engine::diagnostics(&e.store.root,&e.store.settings().unwrap());
 assert!(t.contains("== settings ==")&&t.contains("\"render\": \"python\"")&&t.contains("worker-fallbacks.jsonl")&&t.contains("\"action\":\"rerun\"")&&t.contains("worker-engine-changes.jsonl")&&t.contains("\"to\":\"python\""),"{t}");
 assert!(t.ends_with("\n== startup-errors.log ==\n2026-11-21T08:00:00+07:00 1.0.20 panicked at src\\lib.rs:1:1: Failed to setup app\n"),"{t}");
}
fn a_job_cancelled_and_retried_while_its_batch_runs_stays_queued(){
 let e=setup(json!([{"do":"item","index":0},{"do":"sleep","ms":1500},{"do":"item","index":1},ok(json!({"count":2}))]),json!([]));
 let ids:Vec<String>=(0..2).map(|i|e.store.enqueue("tts",None,json!({"text":format!("câu {i}")})).unwrap()["id"].as_str().unwrap().to_string()).collect();
 let mut jobs=vec![e.store.claim_next().unwrap().unwrap()];jobs.extend(e.store.claim_queued("tts",31).unwrap());
 thread::scope(|t|{let run=t.spawn(||e.rt.execute(&e.store,&jobs));
  while e.store.job(&ids[0]).unwrap()["status"]!="succeeded"&&!run.is_finished(){thread::sleep(Duration::from_millis(20))}
  e.store.cancel(&ids[1]).unwrap();e.store.retry(&ids[1]).unwrap();
  // As the queue does: the run ends CANCELLED when its poll falls between the two calls or before the worker has left.
  if let Err(m)=run.join().unwrap(){for id in &ids{e.store.fail(id,&m).unwrap()}}});
 let (a,b)=(e.store.job(&ids[0]).unwrap(),e.store.job(&ids[1]).unwrap());
 assert_eq!((a["status"].as_str(),b["status"].as_str(),b["error"].as_str()),(Some("succeeded"),Some("queued"),None));
 assert_eq!(e.store.claim_next().unwrap().unwrap()["id"],ids[1].as_str()); // and it is the next to run
}
fn a_failed_item_keeps_its_reason_when_its_worker_is_stopped_after_the_last_item(){
 let e=setup(json!([{"do":"item","index":0,"error":{"code":"INVALID_TEXT","message":"Văn bản trống."}},{"do":"sleep","ms":1500},ok(json!({"count":1}))]),json!([]));
 let (jobs,r)=e.tts(1);let id=jobs[0]["id"].as_str().unwrap();assert_eq!(r,Ok(())); // over, not cancelled, though the worker had not left yet
 assert_eq!(e.store.job(id).unwrap()["error"],"INVALID_TEXT: Văn bản trống.");
}
fn cancelling_a_job_kills_what_its_worker_started(){
 let dir=tempfile::tempdir().unwrap();let pidfile=dir.path().join("grandchild.pid");
 let e=Arc::new(setup(json!([{"do":"grandchild","pidfile":pidfile},{"do":"sleep","ms":60000}]),json!([ok(json!({"done":1}))])));
 let j=e.store.enqueue("model_download",None,json!({"model_id":"whisper-small"})).unwrap();let job=e.store.claim_next().unwrap().unwrap();
 let worker={let e=e.clone();thread::spawn(move||e.rt.execute(&e.store,&[job]))};
 for _ in 0..400{if pidfile.exists()&&!fs::read_to_string(&pidfile).unwrap_or_default().is_empty(){break}thread::sleep(Duration::from_millis(50))}
 let pid=fs::read_to_string(&pidfile).unwrap();assert!(running(&pid),"the grandchild should be alive before the cancel");
 e.store.cancel(j["id"].as_str().unwrap()).unwrap();
 assert_eq!(worker.join().unwrap().unwrap_err(),"CANCELLED");
 for _ in 0..100{if !running(&pid){return}thread::sleep(Duration::from_millis(50))}
 panic!("grandchild {pid} survived the cancel");
}
fn running(pid:&str)->bool{let o=std::process::Command::new("tasklist").args(["/FI",&format!("PID eq {pid}"),"/NH"]).output().unwrap();String::from_utf8_lossy(&o.stdout).contains(pid)}

fn main(){
 let exe=std::env::current_exe().unwrap();
 if matches!(exe.file_stem().and_then(|s|s.to_str()),Some("python"|"vang-worker")){return fake_worker(&exe)}
 let cases:&[(&str,fn())]=&[
  ("a_job_makes_one_voice_of_all_recordings_natively_and_leaves_no_trace_of_them",a_job_makes_one_voice_of_all_recordings_natively_and_leaves_no_trace_of_them),
  ("recordings_are_compared_natively_without_a_job_or_a_file_left",recordings_are_compared_natively_without_a_job_or_a_file_left),
  ("a_newer_comparison_ends_the_older_one",a_newer_comparison_ends_the_older_one),
  ("every_eligible_exit_code_reruns_on_python_and_is_logged",every_eligible_exit_code_reruns_on_python_and_is_logged),
  ("an_out_of_memory_exit_is_not_eligible",an_out_of_memory_exit_is_not_eligible),
  ("a_crash_after_the_result_keeps_the_job_succeeded_and_is_logged",a_crash_after_the_result_keeps_the_job_succeeded_and_is_logged),
  ("a_panic_on_item_two_of_three_keeps_item_one_and_reruns_the_rest_on_python",a_panic_on_item_two_of_three_keeps_item_one_and_reruns_the_rest_on_python),
  ("a_terminal_engine_error_before_the_result_reruns_on_python",a_terminal_engine_error_before_the_result_reruns_on_python),
  ("an_error_about_the_input_is_final_and_never_reruns",an_error_about_the_input_is_final_and_never_reruns),
  ("an_item_error_on_item_two_of_three_reruns_only_that_item_through_the_index_path",an_item_error_on_item_two_of_three_reruns_only_that_item_through_the_index_path),
  ("an_invalid_text_item_does_not_rerun",an_invalid_text_item_does_not_rerun),
  ("a_first_job_that_cannot_be_prepared_fails_alone",a_first_job_that_cannot_be_prepared_fails_alone),
  ("a_failed_diarization_process_reruns_the_whole_transcription_on_python",a_failed_diarization_process_reruns_the_whole_transcription_on_python),
  ("a_model_check_failure_keeps_the_transcript_without_speakers",a_model_check_failure_keeps_the_transcript_without_speakers),
  ("an_undecodable_transcription_input_is_final_while_a_worker_error_reruns_on_python",an_undecodable_transcription_input_is_final_while_a_worker_error_reruns_on_python),
  ("the_user_can_pin_an_operation_to_python_and_the_change_is_logged",the_user_can_pin_an_operation_to_python_and_the_change_is_logged),
  ("the_separation_runtime_download_stays_on_python",the_separation_runtime_download_stays_on_python),
  ("a_separation_with_a_missing_pack_file_fails_at_job_start_without_running_python",a_separation_with_a_missing_pack_file_fails_at_job_start_without_running_python),
  ("cloned_voices_route_by_reference_format_and_take_checks_run_natively",cloned_voices_route_by_reference_format_and_take_checks_run_natively),
  ("the_release_routes_stt_with_speakers_to_the_native_worker",the_release_routes_stt_with_speakers_to_the_native_worker),
  ("an_imported_take_leaves_no_second_copy_in_its_job_folder",an_imported_take_leaves_no_second_copy_in_its_job_folder),
  ("status_reports_the_native_worker",status_reports_the_native_worker),
  ("diagnostics_hold_the_settings_and_both_logs",diagnostics_hold_the_settings_and_both_logs),
  ("a_job_cancelled_and_retried_while_its_batch_runs_stays_queued",a_job_cancelled_and_retried_while_its_batch_runs_stays_queued),
  ("a_failed_item_keeps_its_reason_when_its_worker_is_stopped_after_the_last_item",a_failed_item_keeps_its_reason_when_its_worker_is_stopped_after_the_last_item),
  ("cancelling_a_job_kills_what_its_worker_started",cancelling_a_job_kills_what_its_worker_started),
  ("a_reading_arrives_in_order_and_leaves_nothing_behind",a_reading_arrives_in_order_and_leaves_nothing_behind),
  ("a_reading_the_native_worker_fails_goes_on_in_order_on_python",a_reading_the_native_worker_fails_goes_on_in_order_on_python),
  ("a_reading_skips_what_has_no_words_and_says_why_when_nothing_has",a_reading_skips_what_has_no_words_and_says_why_when_nothing_has),
  ("a_stopped_reading_ends_its_worker_and_a_missing_voice_is_named",a_stopped_reading_ends_its_worker_and_a_missing_voice_is_named)];
 let filter=std::env::args().skip(1).find(|a|!a.starts_with('-'));let mut failed=0;
 for (name,case) in cases.iter().filter(|(n,_)|filter.as_ref().is_none_or(|f|n.contains(f.as_str()))){
  match std::panic::catch_unwind(case){Ok(())=>println!("test {name} ... ok"),Err(_)=>{failed+=1;println!("test {name} ... FAILED")}}
 }
 println!("test result: {}. {failed} failed",if failed==0{"ok"}else{"FAILED"});
 if failed>0{std::process::exit(1)}
}
