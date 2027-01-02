use chrono::Utc;
use miniz_oxide::{deflate::compress_to_vec,inflate::decompress_to_vec_with_limit};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicU32, Ordering}, Mutex}};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;
/// `models` is `root/models`; the command line, whose store is its own, points it at the app's.
pub struct Store { db: Mutex<Connection>, pub root: PathBuf, pub models: PathBuf, /// How many jobs in a row were claimed before an older one.
 passed: AtomicU32, /// Whether careful readings have their readings compared here (`Runtime::compares`). Without that they are as quick as any other and wait like one.
 pub compared: AtomicBool }
/// The jobs that can run now: a reading with a voice that is being made (`$fit`: the states of its `voice_fit`) waits for it, so that it is read with
/// the best there is.
macro_rules! ready{($fit:literal)=>{concat!("status='queued' AND (kind<>'tts' OR coalesce(json_extract(data,'$.payload.voice_id'),'') NOT IN (SELECT json_extract(data,'$.payload.voice_id') FROM jobs WHERE status IN (",$fit,") AND kind='voice_fit'))")}}
/// When the oldest quick reading that waits for this `voice_fit` was asked for; null without one.
macro_rules! awaited{()=>{"CASE WHEN kind='voice_fit' THEN (SELECT min(r.created_at) FROM jobs r WHERE r.status='queued' AND r.kind='tts' AND NOT (:compared AND json_extract(r.data,'$.payload.careful') IS 1) AND json_extract(r.data,'$.payload.voice_id')=json_extract(jobs.data,'$.payload.voice_id')) END"}}
/// The one rule of the queue: previews; quick jobs by age; separations and the making of voices; careful readings. A making that a quick reading waits
/// for has the place of that reading, so that no later job goes before the two, and one that gave way three times (`give_way`) goes by its age at the
/// latest. `claim_next` sees to it that nothing waits for ever.
macro_rules! order{()=>{concat!(" ORDER BY kind<>'clone_preview',CASE WHEN :compared AND json_extract(data,'$.payload.careful') IS 1 THEN 2 WHEN kind='separate' OR kind='voice_fit' AND coalesce(json_extract(data,'$.gave_way'),0)<3 AND (",awaited!(),") IS NULL THEN 1 ELSE 0 END,CASE WHEN coalesce(json_extract(data,'$.gave_way'),0)<3 THEN coalesce(",awaited!(),",created_at) ELSE min(created_at,coalesce(",awaited!(),",created_at)) END LIMIT 1")}}
/// No making of a voice runs while the next job is claimed: one that says so was left behind (its failure could not be written down, the disk was full),
/// and no reading waits for it. The runtime runs it every 300 ms while idle; the `jobs_status` index keeps it off a scan of every job.
pub const CLAIM_NEXT:&str=concat!("SELECT data FROM jobs WHERE ",ready!("'queued'"),order!());
/// The job that has waited longest of those that can run.
const CLAIM_OLDEST:&str=concat!("SELECT data FROM jobs WHERE ",ready!("'queued'")," ORDER BY created_at LIMIT 1");
/// So many jobs in a row may go before an older one.
const PASSED_OVER:u32=10;
fn now() -> String { Utc::now().to_rfc3339() }
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
fn parse(s: String) -> Result<Value> { serde_json::from_str(&s).map_err(err) }
fn ident(v: &Value, key: &str) -> Result<String> { v[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(|| format!("INVALID_FIELD: {key}")) }
const CONFLICT:&str="REVISION_CONFLICT: Dự án đã thay đổi. Hãy tải lại trước khi lưu.";
const CORRUPT:&str="VERSION_CORRUPT: Phiên bản này không đọc được.";
const VERSION_ERRORS:&str="version-errors.jsonl";
const VERSION_GAP_SECS:i64=600;
const KEEP_VERSIONS:i64=30;
const KEEP_BEFORE_RESTORE:i64=5;
const MAX_VERSION_BYTES:i64=32*1024*1024;
const MAX_INFLATED:usize=256*1024*1024;
/// A persistent version-write failure logs once per save; past this size the log stops growing.
const MAX_VERSION_LOG:u64=256*1024;
/// The most recordings one voice holds (`RECORDINGS` in src/Recordings.tsx, `MAX_RECORDINGS` in the worker's clone.rs).
pub const MAX_RECORDINGS:usize=20;
/// The files that can become an asset with sound, by their extension.
pub const MEDIA:[&str;14]=["wav","mp3","flac","ogg","opus","m4a","m4b","aac","mp4","mov","mkv","webm","wma","aiff"];
/// The asset ids of a reference voice, the recording it reads from first.
pub fn recordings(v:&Value)->Vec<String>{std::iter::once(&v["reference_asset_id"]).chain(v["more_asset_ids"].as_array().into_iter().flatten()).filter_map(|a|a.as_str().map(str::to_string)).collect()}
/// What the worker made of a recording so that it can read with it, kept in `samples`. The version is in the name: another worker may make other numbers of the same sound.
pub fn enrolled_name(asset:&str)->String{format!("{asset}.{}.voice",env!("CARGO_PKG_VERSION"))}
/// Whether a job that waits or runs names this voice or recording.
fn busy(tx:&rusqlite::Transaction,key:&str)->Result<bool>{tx.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE status IN ('queued','running') AND instr(data,?1))",[key],|r|r.get(0)).map_err(err)}
fn put_job(tx:&Connection,kind:&str,project:Option<&str>,payload:Value)->Result<Value>{
 let j=json!({"id":Uuid::new_v4().to_string(),"kind":kind,"project_id":project,"payload":payload,"status":"queued","progress":0.0,"error":null,"result":null,"created_at":now(),"updated_at":now()});
 tx.execute("INSERT INTO jobs VALUES(?1,?2,?3,'queued',?4,?5)",params![j["id"].as_str(),kind,project,j["created_at"].as_str(),j.to_string()]).map_err(err)?;Ok(j)
}
/// Ends the jobs that still make this voice: of recordings it no longer has, or of fewer than it has now.
fn end_fits(tx:&Connection,voice:&str)->Result<()>{
 let old:Vec<String>={let mut q=tx.prepare("SELECT data FROM jobs WHERE kind='voice_fit' AND status IN ('queued','running')").map_err(err)?;let r=q.query_map([],|r|r.get(0)).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};
 for d in old{let mut j=parse(d)?;if j["payload"]["voice_id"]!=voice{continue}
  j["status"]=json!("cancelled");j["updated_at"]=json!(now());tx.execute("UPDATE jobs SET status='cancelled',data=?1 WHERE id=?2",params![j.to_string(),j["id"].as_str()]).map_err(err)?;}
 Ok(())
}
/// Moves a job from one of the states in `from` to `status`; INVALID_JOB_STATE when it is in another one.
fn turn(tx:&Connection,id:&str,from:&[&str],status:&str,error:Option<&str>)->Result<Value>{let d:String=tx.query_row("SELECT data FROM jobs WHERE id=?1",[id],|r|r.get(0)).map_err(|_|"JOB_NOT_FOUND".to_string())?;let mut j=parse(d)?;if !from.contains(&j["status"].as_str().unwrap_or("")){return Err("INVALID_JOB_STATE".into())}j["status"]=json!(status);j["updated_at"]=json!(now());j["error"]=json!(error);if status=="queued"{j["progress"]=json!(0);j["result"]=Value::Null;}tx.execute("UPDATE jobs SET status=?1,data=?2 WHERE id=?3",params![status,j.to_string(),id]).map_err(err)?;Ok(j)}
fn start_fit(tx:&Connection,v:&Value)->Result<()>{let id=v["id"].as_str().unwrap_or("");end_fits(tx,id)?;put_job(tx,"voice_fit",None,json!({"voice_id":id,"name":v["name"]})).map(|_|())}
/// The files `samples` may hold for a recording.
pub(crate) fn kept_samples(asset:&str)->[String;2]{[format!("{asset}.wav"),enrolled_name(asset)]}
/// The rules a project must meet to be stored: what a client save and a restored version both pass.
fn check(p:&Value)->Result<()>{
 ident(p,"id")?; let name=ident(p,"name")?;
 p["revision"].as_i64().ok_or("INVALID_REVISION")?;
 if name.len()>512 {return Err("INVALID_NAME".into())}
 let segments=p["segments"].as_array().ok_or("INVALID_SEGMENTS")?;
 let mut ids=std::collections::HashSet::new();
 for s in segments {
  if !ids.insert(ident(s,"id")?) {return Err("INVALID_SEGMENT: duplicate id".into())}
  for k in ["gap_ms","trim_start_ms","fade_in_ms","fade_out_ms"] { if !s[k].is_null() && s[k].as_f64().filter(|x| x.is_finite() && *x>=0.0 && *x<=3_600_000.0).is_none(){return Err(format!("INVALID_SEGMENT: {k}"))} }
  if let Some(g)=s["gain_db"].as_f64(){if !(-60.0..=24.0).contains(&g){return Err("INVALID_SEGMENT: gain_db".into())}}
  if let Some(end)=s["trim_end_ms"].as_f64(){if end<=s["trim_start_ms"].as_f64().unwrap_or(0.0){return Err("INVALID_SEGMENT: trim range".into())}}
 }
 for t in p["transcript"].as_array().ok_or("INVALID_TRANSCRIPT")? {let a=t["start_ms"].as_f64().ok_or("INVALID_TIMESTAMP")?;let b=t["end_ms"].as_f64().ok_or("INVALID_TIMESTAMP")?;if a<0.0||b<=a{return Err("INVALID_TIMESTAMP".into())}}
 Ok(())
}
/// Takes are append-only and written by finished TTS jobs; keep any the client (or a restored version) has not seen yet.
fn keep_takes(p:&mut Value,stored:&Value,carry_selection:bool){
 let olds:std::collections::HashMap<&str,&Value>=stored["segments"].as_array().into_iter().flatten().filter_map(|s|Some((s["id"].as_str()?,s))).collect();
 for seg in p["segments"].as_array_mut().into_iter().flatten() {
  let Some(old)=seg["id"].as_str().and_then(|id|olds.get(id).copied()) else {continue};
  if !seg["takes"].is_array(){seg["takes"]=json!([])}
  for t in old["takes"].as_array().into_iter().flatten() { let takes=seg["takes"].as_array_mut().unwrap(); if !takes.iter().any(|x|x["id"]==t["id"]){takes.push(t.clone())} }
  // A take the server selected comes with the trim it set from the take's speech edges. A restore carries nothing: restored text must not select newer audio.
  if carry_selection&&seg["selected_take_id"].is_null()&&!old["selected_take_id"].is_null(){for k in ["selected_take_id","trim_start_ms","trim_end_ms"]{seg[k]=old[k].clone()}}
 }
}
fn blank(p:&Value)->bool{["segments","transcript"].iter().all(|k|p[k].as_array().is_none_or(|a|a.is_empty()))}
/// True when the newest automatic version (by write order) is older than ten minutes, absent or dated in the future.
fn version_due(c:&Connection,pid:&str)->Result<bool>{
 let t:Option<String>=c.query_row("SELECT created_at FROM project_versions WHERE project_id=?1 AND reason='auto' ORDER BY rowid DESC LIMIT 1",[pid],|r|r.get(0)).optional().map_err(err)?;
 let age=t.and_then(|t|chrono::DateTime::parse_from_rfc3339(&t).ok()).map(|t|(Utc::now()-t.with_timezone(&Utc)).num_seconds());
 Ok(age.is_none_or(|a|!(0..=VERSION_GAP_SECS).contains(&a)))
}
/// Stores `p` deflated as a version of the project (`state_at` is when `p` was last edited), then applies the retention rules.
/// `keep` is a version id retention must not remove (the one a restore reads), or "".
fn insert_version(c:&Connection,pid:&str,revision:i64,state_at:&str,reason:&str,p:&Value,keep:&str)->Result<()>{
 let count=|k:&str|p[k].as_array().map_or(0,|a|a.len() as i64);
 let chars:i64=p["segments"].as_array().into_iter().flatten().map(|s|s["text"].as_str().map_or(0,|t|t.chars().count() as i64)).sum();
 let data=compress_to_vec(p.to_string().as_bytes(),6);
 c.execute("INSERT INTO project_versions(id,project_id,revision,state_at,created_at,reason,segments,transcript,chars,bytes,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
  params![Uuid::new_v4().to_string(),pid,revision,state_at,now(),reason,count("segments"),count("transcript"),chars,data.len() as i64,data]).map_err(err)?;
 prune(c,pid,keep)
}
/// At most 5 `before_restore` rows (so restores cannot push out the automatic history), then 30 rows, then 32 MiB, always keeping the newest
/// and `keep`, which ranks first in each limit so the totals stay 5 and 30.
fn prune(c:&Connection,pid:&str,keep:&str)->Result<()>{
 c.execute("DELETE FROM project_versions WHERE project_id=?1 AND reason='before_restore' AND id NOT IN (SELECT id FROM project_versions WHERE project_id=?1 AND reason='before_restore' ORDER BY id=?3 DESC,created_at DESC,rowid DESC LIMIT ?2)",params![pid,KEEP_BEFORE_RESTORE,keep]).map_err(err)?;
 c.execute("DELETE FROM project_versions WHERE project_id=?1 AND id NOT IN (SELECT id FROM project_versions WHERE project_id=?1 ORDER BY id=?3 DESC,created_at DESC,rowid DESC LIMIT ?2)",params![pid,KEEP_VERSIONS,keep]).map_err(err)?;
 let sizes:Vec<(String,i64)>={let mut q=c.prepare("SELECT id,bytes FROM project_versions WHERE project_id=?1 ORDER BY created_at DESC,rowid DESC").map_err(err)?;let r=q.query_map([pid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};
 let mut sum=0;
 for (i,(id,bytes)) in sizes.iter().enumerate(){sum+=*bytes;if i>0&&sum>MAX_VERSION_BYTES&&id.as_str()!=keep{c.execute("DELETE FROM project_versions WHERE id=?1",[id]).map_err(err)?;}}
 Ok(())
}

impl Store {
 pub fn open(root: &Path) -> Result<Self> {
  fs::create_dir_all(root.join("assets")).map_err(err)?;
  fs::create_dir_all(root.join("models")).map_err(err)?;
  fs::create_dir_all(root.join("jobs")).map_err(err)?;
  let db = Connection::open(root.join("studio.sqlite3")).map_err(err)?;
  db.busy_timeout(std::time::Duration::from_secs(5)).map_err(err)?;
  db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
   CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, revision INTEGER NOT NULL, updated_at TEXT NOT NULL, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, kind TEXT NOT NULL, project_id TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);
   CREATE INDEX IF NOT EXISTS jobs_status ON jobs(status, created_at);
   CREATE TABLE IF NOT EXISTS assets(id TEXT PRIMARY KEY, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS voices(id TEXT PRIMARY KEY, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS project_versions(
    id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL, state_at TEXT NOT NULL, created_at TEXT NOT NULL, reason TEXT NOT NULL,
    segments INTEGER NOT NULL, transcript INTEGER NOT NULL, chars INTEGER NOT NULL, bytes INTEGER NOT NULL, data BLOB NOT NULL);
   CREATE INDEX IF NOT EXISTS project_versions_by_project ON project_versions(project_id, created_at);
   PRAGMA user_version=2;").map_err(err)?;
  let s = Self{db:Mutex::new(db),root:root.to_owned(),models:root.join("models"),passed:AtomicU32::new(0),compared:AtomicBool::new(true)};
  let running:Vec<String>={let db=s.db.lock().map_err(err)?;let mut q=db.prepare("SELECT data FROM jobs WHERE status='running'").map_err(err)?;let r=q.query_map([],|r|r.get(0)).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};
  for d in running { let mut j=parse(d)?;
   // Nobody asked for the making of a voice by name, so nobody would think of trying it again: it goes on by itself.
   if j["kind"]=="voice_fit"{j["status"]=json!("queued");j["progress"]=json!(0);}else{j["status"]=json!("interrupted"); j["error"]=json!("Phiên trước dừng giữa chừng. Chọn thử lại.");} s.write_job(&j)?;
   // A separation, a render or a transcription cut off by a crash leaves its partial files; it restarts from zero anyway.
   if let (true,Some(id))=(crate::runtime::leaves_partials(&j["kind"]),j["id"].as_str()){crate::runtime::remove_partials(&root.join("jobs").join(id));} }
  Ok(s)
 }
 pub fn create_project(&self, name: &str) -> Result<Value> {
  if name.trim().is_empty() || name.len()>512 { return Err("INVALID_NAME".into()) }
  let p=json!({"id":Uuid::new_v4().to_string(),"name":name.trim(),"revision":0,"updated_at":now(),"segments":[],"transcript":[],"dictionary":{},"source_asset_id":null});
  self.db.lock().map_err(err)?.execute("INSERT INTO projects VALUES(?1,?2,0,?3,?4)",params![p["id"].as_str(),p["name"].as_str(),p["updated_at"].as_str(),p.to_string()]).map_err(err)?;
  Ok(p)
 }
 pub fn load_project(&self,id:&str)->Result<Value>{ let db=self.db.lock().map_err(err)?; let data:String=db.query_row("SELECT data FROM projects WHERE id=?1",[id],|r|r.get(0)).map_err(|_|"PROJECT_NOT_FOUND".to_string())?; parse(data) }
 pub fn list_projects(&self)->Result<Vec<Value>>{ let db=self.db.lock().map_err(err)?; let mut q=db.prepare("SELECT id,name,revision,updated_at FROM projects ORDER BY updated_at DESC").map_err(err)?; let r=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"updated_at":r.get::<_,String>(3)?}))).map_err(err)?; r.collect::<std::result::Result<Vec<_>,_>>().map_err(err) }
 pub fn save_project(&self,mut p:Value)->Result<Value>{
  check(&p)?;
  let id=ident(&p,"id")?; let name=ident(&p,"name")?;
  let revision=p["revision"].as_i64().ok_or("INVALID_REVISION")?;
  p["revision"]=json!(revision+1);p["updated_at"]=json!(now());
  let mut db=self.db.lock().map_err(err)?;
  let mut tx=db.transaction().map_err(err)?;
  let row:Option<(i64,String,String)>=tx.query_row("SELECT revision,updated_at,data FROM projects WHERE id=?1",[&id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional().map_err(err)?;
  let Some((stored_rev,stored_at,d))=row.filter(|r|r.0==revision) else {return Err(CONFLICT.into())};
  let stored=parse(d)?;
  keep_takes(&mut p,&stored,true);
  // The version is a bonus: its failure rolls back to the savepoint, is logged, and never fails the save.
  if !blank(&stored) {
   let r=tx.savepoint().map_err(err).and_then(|sp|{if version_due(&sp,&id)?{insert_version(&sp,&id,stored_rev,&stored_at,"auto",&stored,"")?}sp.commit().map_err(err)});
   if let Err(e)=r {self.log_version_error(&id,&e);
    // An error that made SQLite end the whole transaction: the UPDATE below would run outside it and commit alone while the save reports failure.
    if tx.is_autocommit(){return Err(e)}}
  }
  let n=tx.execute("UPDATE projects SET name=?1,revision=?2,updated_at=?3,data=?4 WHERE id=?5 AND revision=?6",params![name,revision+1,p["updated_at"].as_str(),p.to_string(),id,revision]).map_err(err)?;
  if n!=1{return Err(CONFLICT.into())}
  tx.commit().map_err(err)?;Ok(p)
 }
 pub fn list_versions(&self,project_id:&str)->Result<Vec<Value>>{let db=self.db.lock().map_err(err)?;let mut q=db.prepare("SELECT id,project_id,revision,state_at,created_at,reason,segments,transcript,chars,bytes FROM project_versions WHERE project_id=?1 ORDER BY created_at DESC,rowid DESC").map_err(err)?;let r=q.query_map([project_id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"project_id":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"state_at":r.get::<_,String>(3)?,"created_at":r.get::<_,String>(4)?,"reason":r.get::<_,String>(5)?,"segments":r.get::<_,i64>(6)?,"transcript":r.get::<_,i64>(7)?,"chars":r.get::<_,i64>(8)?,"bytes":r.get::<_,i64>(9)?}))).map_err(err)?;r.collect::<std::result::Result<Vec<_>,_>>().map_err(err)}
 /// Makes a stored version the current state in one transaction. The state it replaces is kept as a `before_restore` version, the current
 /// name stays, and takes the version lacks are kept. Refused on a stale revision or while the project has queued or running jobs.
 pub fn restore_version(&self,project_id:&str,version_id:&str,revision:i64)->Result<Value>{
  let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;
  let (rev,name,at,d)=tx.query_row("SELECT revision,name,updated_at,data FROM projects WHERE id=?1",[project_id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?))).optional().map_err(err)?.ok_or("PROJECT_NOT_FOUND")?;
  if rev!=revision {return Err(CONFLICT.into())}
  let busy:i64=tx.query_row("SELECT count(*) FROM jobs WHERE project_id=?1 AND status IN ('queued','running')",[project_id],|r|r.get(0)).map_err(err)?;
  if busy>0 {return Err("PROJECT_BUSY: Dự án đang có việc chạy hoặc chờ. Chờ xong, hoặc mở Hàng đợi và hủy các việc đang chờ, rồi khôi phục.".into())}
  let blob:Vec<u8>=tx.query_row("SELECT data FROM project_versions WHERE id=?1 AND project_id=?2",[version_id,project_id],|r|r.get(0)).optional().map_err(err)?.ok_or("VERSION_NOT_FOUND: Phiên bản này không còn. Mở lại lịch sử phiên bản.")?;
  let current=parse(d)?;
  // Everything the version can get wrong is found before anything is written.
  let mut p:Value=decompress_to_vec_with_limit(&blob,MAX_INFLATED).ok().and_then(|b|serde_json::from_slice(&b).ok()).filter(Value::is_object).ok_or(CORRUPT)?;
  p["id"]=json!(project_id);p["name"]=json!(name);
  keep_takes(&mut p,&current,false);
  p["revision"]=json!(rev+1);p["updated_at"]=json!(now());
  check(&p).map_err(|_|CORRUPT.to_string())?;
  insert_version(&tx,project_id,rev,&at,"before_restore",&current,version_id)?;
  let n=tx.execute("UPDATE projects SET name=?1,revision=?2,updated_at=?3,data=?4 WHERE id=?5 AND revision=?6",params![name,rev+1,p["updated_at"].as_str(),p.to_string(),project_id,rev]).map_err(err)?;
  if n!=1 {return Err(CONFLICT.into())}
  tx.commit().map_err(err)?;Ok(p)
 }
 fn log_version_error(&self,pid:&str,e:&str){let path=self.root.join(VERSION_ERRORS);if fs::metadata(&path).is_ok_and(|m|m.len()>MAX_VERSION_LOG){return}if let Ok(mut f)=fs::OpenOptions::new().create(true).append(true).open(path){let _=writeln!(f,"{}",json!({"at":now(),"project_id":pid,"error":e}));}}
 /// The text of `export_diagnostics`: the worker diagnostics plus the log of failed version writes.
 pub fn diagnostics(&self)->Result<String>{
  let log=fs::read_to_string(self.root.join(VERSION_ERRORS)).ok().filter(|t|!t.trim().is_empty()).unwrap_or_else(||"(empty)\n".into());
  Ok(format!("{}\n== {VERSION_ERRORS} ==\n{log}",crate::engine::diagnostics(&self.root,&self.settings()?)))
 }
 /// Refused while the project has queued or running jobs. Its failed, cancelled and interrupted jobs (no output) go with it,
 /// and so do its succeeded tts jobs (each only fed a take of this project). Other succeeded ones stay: other projects find
 /// separation stems by asset id, renders are saved from the queue, and a transcript can be applied to another project.
 pub fn delete_project(&self,id:&str)->Result<()> { let mut db=self.db.lock().map_err(err)?; let tx=db.transaction().map_err(err)?; let n:i64=tx.query_row("SELECT count(*) FROM jobs WHERE project_id=?1 AND status IN ('queued','running')",[id],|r|r.get(0)).map_err(err)?;if n>0{return Err("PROJECT_BUSY: Dự án đang có việc chạy hoặc chờ. Chờ xong, hoặc mở Hàng đợi và hủy các việc đang chờ, rồi xóa.".into())}tx.execute("DELETE FROM jobs WHERE project_id=?1 AND (status IN ('failed','cancelled','interrupted') OR (status='succeeded' AND kind='tts'))",[id]).map_err(err)?;tx.execute("DELETE FROM projects WHERE id=?1",[id]).map_err(err)?;tx.commit().map_err(err) }
 pub fn enqueue(&self,kind:&str,project:Option<&str>,payload:Value)->Result<Value>{
  if !["tts","stt","render","model_download","clone_preview","separate","voice_fit"].contains(&kind){return Err("INVALID_JOB_KIND".into())}
  // One transaction for the check and the insert, so a concurrent delete_project cannot fall between them.
  let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;
  if kind=="voice_fit"{end_fits(&tx,payload["voice_id"].as_str().unwrap_or(""))?;}
  if let Some(id)=project {tx.query_row("SELECT 1 FROM projects WHERE id=?1",[id],|_|Ok(())).map_err(|_|"PROJECT_NOT_FOUND".to_string())?;}
  let j=put_job(&tx,kind,project,payload)?;tx.commit().map_err(err)?;Ok(j)
 }
 fn write_job(&self,j:&Value)->Result<()> {self.db.lock().map_err(err)?.execute("UPDATE jobs SET status=?1,data=?2 WHERE id=?3",params![j["status"].as_str(),j.to_string(),j["id"].as_str()]).map_err(err)?;Ok(())}
 pub fn list_jobs(&self)->Result<Vec<Value>>{let db=self.db.lock().map_err(err)?;let mut q=db.prepare("SELECT data FROM jobs ORDER BY created_at DESC").map_err(err)?;let rows=q.query_map([],|r|r.get::<_,String>(0)).map_err(err)?;rows.map(|r|parse(r.map_err(err)?)).collect()}
 pub fn job(&self,id:&str)->Result<Value>{let s=self.db.lock().map_err(err)?.query_row("SELECT data FROM jobs WHERE id=?1",[id],|r|r.get::<_,String>(0)).map_err(|_|"JOB_NOT_FOUND".to_string())?;parse(s)}
 pub fn claim_next(&self)->Result<Option<Value>>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let Some(next)=tx.query_row(CLAIM_NEXT,[self.compared.load(Ordering::Relaxed)],|r|r.get::<_,String>(0)).optional().map_err(err)? else{return Ok(None)};
  let oldest=tx.query_row(CLAIM_OLDEST,[],|r|r.get::<_,String>(0)).optional().map_err(err)?.unwrap_or_default();let passed=if oldest==next{0}else{self.passed.load(Ordering::Relaxed)+1};let (d,passed)=if passed>PASSED_OVER{(oldest,0)}else{(next,passed)};self.passed.store(passed,Ordering::Relaxed);let mut j=parse(d)?;j["status"]=json!("running");j["updated_at"]=json!(now());tx.execute("UPDATE jobs SET status='running',data=?1 WHERE id=?2",params![j.to_string(),j["id"].as_str()]).map_err(err)?;tx.commit().map_err(err)?;Ok(Some(j))}
 /// Up to `limit` more waiting jobs of a kind, without the careful readings unless `careful`.
 pub fn claim_queued(&self,kind:&str,limit:usize,careful:bool)->Result<Vec<Value>>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let rows:Vec<String>={let mut q=tx.prepare(concat!("SELECT data FROM jobs WHERE ",ready!("'queued'")," AND kind=?1 AND (?3 OR json_extract(data,'$.payload.careful') IS NOT 1) ORDER BY created_at LIMIT ?2")).map_err(err)?;let r=q.query_map(params![kind,limit as i64,careful],|r|r.get::<_,String>(0)).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};let mut out=Vec::new();for d in rows{let mut j=parse(d)?;j["status"]=json!("running");j["updated_at"]=json!(now());tx.execute("UPDATE jobs SET status='running',data=?1 WHERE id=?2",params![j.to_string(),j["id"].as_str()]).map_err(err)?;out.push(j);}tx.commit().map_err(err)?;Ok(out)}
 /// Puts the running `voice_fit` back into the queue when a job that goes before it can run; true when it did. It has nothing half done to lose.
 pub fn give_way(&self,id:&str)->Result<bool>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;
  let d:Option<String>=tx.query_row("SELECT data FROM jobs WHERE id=?1 AND status='running' AND coalesce(json_extract(data,'$.gave_way'),0)<3",[id],|r|r.get(0)).optional().map_err(err)?;let Some(d)=d else{return Ok(false)};
  // What would be next if this one waited still. A separation takes as long as it does: none is worth starting again for.
  let (next,kind):(String,String)=tx.query_row(concat!("SELECT id,kind FROM jobs WHERE (id=?1 OR ",ready!("'queued','running'"),")",order!()),params![id,self.compared.load(Ordering::Relaxed)],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)?;if next==id||kind=="separate"{return Ok(false)}
  let mut j=parse(d)?;j["status"]=json!("queued");j["progress"]=json!(0);let times=j["gave_way"].as_u64().unwrap_or(0)+1;j["gave_way"]=json!(times);j["updated_at"]=json!(now());
  if times==3{j["created_at"]=json!(now());} // from now on it goes by age: behind those that wait, before those that come later
  tx.execute("UPDATE jobs SET status='queued',created_at=?3,data=?1 WHERE id=?2",params![j.to_string(),id,j["created_at"].as_str()]).map_err(err)?;tx.commit().map_err(err)?;Ok(true)}
 /// How many jobs of a kind wait; careful readings only when they are as any other (`careful`): else they come last and hold nobody up.
 pub fn waiting(&self,kind:&str,careful:bool)->Result<usize>{self.db.lock().map_err(err)?.query_row("SELECT COUNT(*) FROM jobs WHERE status='queued' AND kind=?1 AND (?2 OR json_extract(data,'$.payload.careful') IS NOT 1)",params![kind,careful],|r|r.get::<_,i64>(0)).map(|n|n as usize).map_err(err)}
 pub fn cancel(&self,id:&str)->Result<Value>{self.transition(id,&["queued","running","failed","cancelled","interrupted"],"cancelled",None)}
 /// Cancels every waiting job in one transaction and returns how many; a running one goes on.
 pub fn cancel_queued(&self)->Result<usize>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let rows:Vec<String>={let mut q=tx.prepare("SELECT data FROM jobs WHERE status='queued'").map_err(err)?;let r=q.query_map([],|r|r.get(0)).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};let n=rows.len();for d in rows{let mut j=parse(d)?;j["status"]=json!("cancelled");j["updated_at"]=json!(now());tx.execute("UPDATE jobs SET status='cancelled',data=?1 WHERE id=?2",params![j.to_string(),j["id"].as_str()]).map_err(err)?;}tx.commit().map_err(err)?;Ok(n)}
 /// The making of a voice takes the place of any other of that voice, and begins anew: at the end of the queue, giving way three times again.
 pub fn retry(&self,id:&str)->Result<Value>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let mut j=turn(&tx,id,&["failed","cancelled","interrupted"],"queued",None)?;
  if j["kind"]=="voice_fit"{end_fits(&tx,j["payload"]["voice_id"].as_str().unwrap_or(""))?;j["created_at"]=json!(now());if let Some(o)=j.as_object_mut(){o.remove("gave_way");}
   tx.execute("UPDATE jobs SET status='queued',created_at=?3,data=?1 WHERE id=?2",params![j.to_string(),id,j["created_at"].as_str()]).map_err(err)?;}
  tx.commit().map_err(err)?;Ok(j)}
 fn transition(&self,id:&str,from:&[&str],status:&str,error:Option<&str>)->Result<Value>{let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let j=turn(&tx,id,from,status,error)?;tx.commit().map_err(err)?;Ok(j)}
 pub fn progress(&self,id:&str,value:f64)->Result<()> {let mut j=self.job(id)?;if j["status"]=="running" {j["progress"]=json!(value.clamp(0.0,1.0));self.db.lock().map_err(err)?.execute("UPDATE jobs SET data=?1 WHERE id=?2 AND status='running'",params![j.to_string(),id]).map_err(err)?;}Ok(())}
 /// Only a running job fails: one cancelled, retried or already finished while its worker went on keeps its state and its error.
 pub fn fail(&self,id:&str,message:&str)->Result<()> {match self.transition(id,&["running"],"failed",Some(message)){Err(e) if e=="INVALID_JOB_STATE"=>Ok(()),r=>r.map(|_|())}}
 pub fn finish(&self,id:&str,result:Value)->Result<Value>{
  let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let d:String=tx.query_row("SELECT data FROM jobs WHERE id=?1",[id],|r|r.get(0)).map_err(err)?;let mut j=parse(d)?;if j["status"]!="running"{return Err("INVALID_JOB_STATE".into())}
  if j["kind"]=="tts" {if let Some(pid)=j["project_id"].as_str(){let d:String=tx.query_row("SELECT data FROM projects WHERE id=?1",[pid],|r|r.get(0)).map_err(err)?;let mut p=parse(d)?;if let Some(s)=p["segments"].as_array_mut().and_then(|ss|ss.iter_mut().find(|s|s["id"]==j["payload"]["segment_id"])) {let mut take=result.clone();/* it can be the id of a recording, which has to go with its voice: only the job knows it */if let Some(t)=take.as_object_mut(){t.remove("voice_state");}take["id"]=json!(Uuid::new_v4().to_string());take["created_at"]=json!(now());if s["selected_take_id"].is_null(){s["selected_take_id"]=take["id"].clone();let start=take["speech_start_ms"].as_f64().unwrap_or(0.0);let end=take["speech_end_ms"].as_f64();let fades=s["fade_in_ms"].as_f64().unwrap_or(0.0)+s["fade_out_ms"].as_f64().unwrap_or(0.0);/* fades set before the take must still fit inside the trim */if end.or(take["duration_ms"].as_f64()).unwrap_or(0.0)-start>=fades{s["trim_start_ms"]=json!(start);s["trim_end_ms"]=json!(end);}else{s["trim_start_ms"]=json!(0.0);s["trim_end_ms"]=json!(null);}}if !s["takes"].is_array(){s["takes"]=json!([])}s["takes"].as_array_mut().unwrap().push(take);tx.execute("UPDATE projects SET data=?1 WHERE id=?2",params![p.to_string(),pid]).map_err(err)?;}}}
  j["status"]=json!("succeeded");j["progress"]=json!(1);j["result"]=result;j["updated_at"]=json!(now());tx.execute("UPDATE jobs SET status='succeeded',data=?1 WHERE id=?2",params![j.to_string(),id]).map_err(err)?;tx.commit().map_err(err)?;Ok(j)
 }
 /// Imports a file the person picked. The same bytes are one asset, which takes the name they came in under last.
 pub fn import_asset(&self,path:&Path)->Result<Value>{
  let a=self.keep_asset(path)?;let id=a["id"].as_str().ok_or("ASSET_NOT_FOUND")?;
  self.db.lock().map_err(err)?.execute("UPDATE assets SET data=json_set(data,'$.name',?2) WHERE id=?1",params![id,path.file_name().unwrap_or_default().to_string_lossy()]).map_err(err)?;self.asset(id)
 }
 /// Stores a file by its content; one that is there already keeps its name.
 pub fn keep_asset(&self,path:&Path)->Result<Value>{self.keep_asset_unless(path,&||false)}
 /// The same, given up with CANCELLED once `stopped`: a long recording takes a while to copy.
 pub fn keep_asset_unless(&self,path:&Path,stopped:&dyn Fn()->bool)->Result<Value>{
  let ext=path.extension().and_then(|s|s.to_str()).unwrap_or("").to_lowercase();if !MEDIA.contains(&ext.as_str()){return Err("UNSUPPORTED_MEDIA".into())}
  let mut input=fs::File::open(path).map_err(err)?;let tmp=self.root.join("assets").join(format!("{}.part",Uuid::new_v4()));let mut out=fs::File::create(&tmp).map_err(err)?;let mut hash=Sha256::new();let mut buf=[0u8;65536];loop{let n=input.read(&mut buf).map_err(err)?;if n==0{break}if stopped(){drop(out);let _=fs::remove_file(&tmp);return Err("CANCELLED".into())}hash.update(&buf[..n]);out.write_all(&buf[..n]).map_err(err)?;}out.sync_all().map_err(err)?;drop(out);let id=format!("{:x}",hash.finalize());let dest=self.root.join("assets").join(format!("{id}.{ext}"));/* over an existing asset too: the same bytes, or the good ones when that file was damaged */if let Err(e)=fs::rename(&tmp,&dest){let _=fs::remove_file(&tmp);if !dest.exists(){return Err(err(e))}}
  let a=json!({"id":id,"path":dest.to_string_lossy(),"name":path.file_name().unwrap_or_default().to_string_lossy(),"duration_ms":null,"sample_rate":null});self.db.lock().map_err(err)?.execute("INSERT OR IGNORE INTO assets VALUES(?1,?2)",params![id,a.to_string()]).map_err(err)?;self.asset(&id)
 }
 /// Makes assets of files that lie in `assets` under a name of their own, each given as (file, id, extension, name): all of them or none.
 /// One that is an asset already keeps its name and place; only the answer has the name given here.
 pub fn keep_parts(&self,parts:&[(PathBuf,String,String,String)])->Result<Vec<Value>>{
  let mut db=self.db.lock().map_err(err)?;let mut new=Vec::new();
  let done=(||{let tx=db.transaction().map_err(err)?;let mut kept=Vec::new();
   for (part,id,ext,name) in parts{
    let old=tx.query_row("SELECT data FROM assets WHERE id=?1",[id],|r|r.get::<_,String>(0)).optional().map_err(err)?.map(parse).transpose()?;
    let mut a=old.unwrap_or_else(||json!({"id":id,"path":self.root.join("assets").join(format!("{id}.{ext}")).to_string_lossy(),"name":name,"duration_ms":null,"sample_rate":null}));
    // Over an asset that is there too, as in `keep_asset_unless`; one that is open just now stays, unless it is damaged.
    let dest=PathBuf::from(a["path"].as_str().ok_or("ASSET_PATH")?);let there=dest.exists();if let Err(e)=fs::rename(part,&dest){if !there{return Err(err(e))}if !crate::voicefile::intact(&dest,id){return Err("RECORDING_IN_USE".into())}}else if !there{new.push(dest);}
    tx.execute("INSERT OR IGNORE INTO assets VALUES(?1,?2)",params![id,a.to_string()]).map_err(err)?;a["name"]=json!(name);kept.push(a);}
   tx.commit().map_err(err)?;Ok(kept)})();
  if done.is_err(){for f in &new{let _=fs::remove_file(f);}}done
 }
 /// Stores the JPEG that `cover::jpeg` made; `name` is the file it came from.
 pub fn keep_cover(&self,jpeg:&[u8],name:&str)->Result<Value>{
  let id=format!("{:x}",Sha256::digest(jpeg));let dest=self.root.join("assets").join(format!("{id}.jpg"));
  if fs::read(&dest).ok().as_deref()!=Some(jpeg){crate::save_over(&dest,|f|fs::write(f,jpeg)).map_err(err)?;}
  let a=json!({"id":id,"path":dest.to_string_lossy(),"name":name,"duration_ms":null,"sample_rate":null});self.db.lock().map_err(err)?.execute("INSERT OR IGNORE INTO assets VALUES(?1,?2)",params![id,a.to_string()]).map_err(err)?;self.asset(&id)
 }
 pub fn asset(&self,id:&str)->Result<Value>{let d=self.db.lock().map_err(err)?.query_row("SELECT data FROM assets WHERE id=?1",[id],|r|r.get::<_,String>(0)).map_err(|_|"ASSET_NOT_FOUND".to_string())?;parse(d)}
 /// The newest first; a new name or recording leaves a voice at its place.
 pub fn list_voices(&self)->Result<Vec<Value>>{let db=self.db.lock().map_err(err)?;let mut q=db.prepare("SELECT data FROM voices ORDER BY rowid DESC").map_err(err)?;let r=q.query_map([],|r|r.get::<_,String>(0)).map_err(err)?;r.map(|v|parse(v.map_err(err)?)).collect()}
 pub fn save_voice(&self,v:Value)->Result<Value>{self.keep_voice(v,false)}
 /// As the app saves a voice: one whose recordings changed is made of them by a job, which takes the place of one still at the old ones. Without
 /// the voice pack it is `fit_due` until `make_due`. A new name alone starts nothing.
 pub fn save_voice_to_make(&self,v:Value)->Result<Value>{self.keep_voice(v,true)}
 fn keep_voice(&self,mut v:Value,make:bool)->Result<Value>{if v["id"].as_str().unwrap_or("").is_empty(){v["id"]=json!(Uuid::new_v4().to_string())}ident(&v,"name")?;if v["kind"]=="reference"{if v["consent"]!=true{return Err("VOICE_CONSENT_REQUIRED".into())}self.check_recordings(&mut v)?;}else if v["kind"]!="preset"{return Err("INVALID_VOICE_KIND".into())}
  let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let old=tx.query_row("SELECT data FROM voices WHERE id=?1",[v["id"].as_str()],|r|r.get::<_,String>(0)).optional().map_err(err)?.map_or(Ok(Value::Null),parse)?;
  // What a job made of the recordings is the store's own: a caller that read the voice before that job ended does not undo it.
  v["fitted"]=old["fitted"].clone();if crate::fitted::file_name(&v).is_none(){if let Some(o)=v.as_object_mut(){o.remove("fitted");}}
  let now=recordings(&v);if let Some(rows)=v.pointer_mut("/fitted/recordings").and_then(Value::as_array_mut){rows.retain(|r|r["id"].as_str().is_some_and(|a|now.iter().any(|n|n==a)));}let before=recordings(&old);let out:Vec<String>=before.iter().filter(|a|!now.contains(a)).cloned().collect();
  let changed=!out.is_empty()||now.iter().any(|a|!before.contains(a));let due=if changed{make&&!crate::fitted::whole(&v)}else{old["fit_due"]==true};
  if let Some(o)=v.as_object_mut(){o.remove("fit_due");}
  if make&&changed{end_fits(&tx,v["id"].as_str().unwrap_or(""))?;}
  if due&&!(changed&&self.voice_pack().is_file()){v["fit_due"]=json!(true);}
  // So does a job that only names the voice, as it is read with.
  for a in out.iter().map(String::as_str).chain((!out.is_empty()).then(||v["id"].as_str().unwrap_or(""))){if busy(&tx,a)?{return Err("VOICE_BUSY".into())}}
  // Only now: the check above would take the new job for one that reads with the voice.
  if due&&v["fit_due"]!=true{start_fit(&tx,&v)?;}
  tx.execute("INSERT INTO voices VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![v["id"].as_str(),v.to_string()]).map_err(err)?;
  // A recording taken out of a voice goes the way it would with the voice.
  let (gone,mut made)=self.forget(&tx,&out)?;made.extend(self.replaced(&old,&v));tx.commit().map_err(err)?;drop(db);self.remove_files(&gone,&made);Ok(v)}
 fn voice_pack(&self)->PathBuf{self.models.join("vieneu-v3").join("installed.json")}
 /// Starts the making of the voices that wait for the voice pack: those saved without it, those made with one that was replaced since, which
 /// would be read from one recording without a word, and those whose job an older version of the app took and could not do.
 pub fn make_due(&self)->Result<()>{
  let pack=self.voice_pack();if !pack.is_file(){return Ok(())}
  let refused:Vec<String>={let db=self.db.lock().map_err(err)?;let mut q=db.prepare("SELECT json_extract(data,'$.payload.voice_id') FROM jobs j WHERE kind='voice_fit' AND status='failed' AND json_extract(data,'$.error') LIKE 'INVALID_JOB_KIND%' AND NOT EXISTS(SELECT 1 FROM jobs l WHERE l.kind='voice_fit' AND l.created_at>j.created_at AND json_extract(l.data,'$.payload.voice_id')=json_extract(j.data,'$.payload.voice_id'))").map_err(err)?;let r=q.query_map([],|r|r.get(0)).map_err(err)?;r.collect::<std::result::Result<_,_>>().map_err(err)?};
  for mut v in self.list_voices()?{let old=v.clone();let sealed=crate::fitted::sealed(pack.parent().unwrap(),&v);
   if v["fit_due"]!=true&&(v["fitted"].is_null()||sealed)&&!refused.iter().any(|r|v["id"]==r.as_str()){continue}
   if let Some(o)=v.as_object_mut(){o.remove("fit_due");if !sealed{o.remove("fitted");}}
   let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;
   // Only the voice as it was looked at: one saved or deleted meanwhile is left to that.
   if tx.execute("UPDATE voices SET data=?2 WHERE id=?1 AND data=?3",params![v["id"].as_str(),v.to_string(),old.to_string()]).map_err(err)?==0{continue}
   start_fit(&tx,&v)?;tx.commit().map_err(err)?;drop(db);self.remove_files(&[],&self.replaced(&old,&v).into_iter().collect::<Vec<_>>());}
  Ok(())}
 /// The file of the made voice `old` had and `now` has not. Another voice with the same one writes it anew (`fitted::file`).
 fn replaced(&self,old:&Value,now:&Value)->Option<PathBuf>{let name=crate::fitted::file_name(old)?;(crate::fitted::file_name(now).as_ref()!=Some(&name)).then(||self.root.join("samples").join(name))}
 /// A voice reads from the recording `reference_asset_id`, all an older version knows; the others of the same person are in `more_asset_ids`,
 /// which a voice of one recording does not have.
 fn check_recordings(&self,v:&mut Value)->Result<()>{
  let more=match &v["more_asset_ids"]{Value::Null=>Vec::new(),m=>m.as_array().cloned().ok_or("INVALID_VOICE: more_asset_ids")?};
  if more.is_empty(){if let Some(o)=v.as_object_mut(){o.remove("more_asset_ids");}self.asset(&ident(v,"reference_asset_id")?)?;return Ok(())}
  let mut ids=vec![ident(v,"reference_asset_id")?];
  for m in &more{let id=m.as_str().ok_or("INVALID_VOICE: more_asset_ids")?.to_string();if ids.contains(&id){return Err("INVALID_VOICE: the same recording twice".into())}ids.push(id);}
  if ids.len()>MAX_RECORDINGS{return Err("INVALID_VOICE: too many recordings".into())}
  for id in &ids{let a=self.asset(id)?;let path=Path::new(a["path"].as_str().unwrap_or(""));
   if !path.extension().and_then(|e|e.to_str()).is_some_and(|e|MEDIA.contains(&e)){return Err("INVALID_VOICE: a recording is not audio".into())}
   if !path.is_file(){return Err("ASSET_NOT_FOUND".into())}}
  Ok(())
 }
 /// Gives a voice what a `voice_fit` job made of its recordings. Refused when one of those is no longer there.
 pub fn set_fitted(&self,id:&str,fitted:Value)->Result<()>{
  let db=self.db.lock().map_err(err)?;let mut v=parse(db.query_row("SELECT data FROM voices WHERE id=?1",[id],|r|r.get::<_,String>(0)).optional().map_err(err)?.ok_or("VOICE_NOT_FOUND")?)?;
  let old=v.clone();v["fitted"]=fitted;if let Some(o)=v.as_object_mut(){o.remove("fit_due");}if !crate::fitted::belongs(&v){return Err("VOICE_CHANGED: Các bản thu đã thay đổi trong lúc nâng cấp. Hãy nâng cấp lại.".into())}
  db.execute("UPDATE voices SET data=?2 WHERE id=?1",params![id,v.to_string()]).map_err(err)?;drop(db);self.remove_files(&[],&self.replaced(&old,&v).into_iter().collect::<Vec<_>>());Ok(())
 }
 /// Removes one of the user's own voices with its recordings: the file, what `samples` holds of it and its cleaned previews, each unless
 /// something else needs it. The takes read with it stay; a segment that still names it has to be given another voice.
 pub fn delete_voice(&self,id:&str)->Result<()>{
  let mut db=self.db.lock().map_err(err)?;let tx=db.transaction().map_err(err)?;let mut made=Vec::new();
  let v=parse(tx.query_row("SELECT data FROM voices WHERE id=?1",[id],|r|r.get::<_,String>(0)).optional().map_err(err)?.ok_or("VOICE_NOT_FOUND")?)?;
  let all=recordings(&v);made.extend(crate::fitted::file_name(&v).map(|n|self.root.join("samples").join(n)));
  end_fits(&tx,id)?;
  for key in std::iter::once(id).chain(all.iter().map(String::as_str)){if busy(&tx,key)?{return Err("VOICE_BUSY".into())}}
  tx.execute("DELETE FROM voices WHERE id=?1",[id]).map_err(err)?;
  let (gone,mut files)=self.forget(&tx,&all)?;made.append(&mut files);
  tx.commit().map_err(err)?;drop(db);
  self.remove_files(&gone,&made);
  Ok(())
 }
 /// Takes recordings no voice has any more out of the database, each unless something else needs it: the files that are to go (`remove_files`).
 fn forget(&self,tx:&rusqlite::Transaction,recordings:&[String])->Result<(Vec<PathBuf>,Vec<PathBuf>)>{
  let (mut gone,mut made):(Vec<PathBuf>,Vec<PathBuf>)=Default::default();let yes=|sql:&str,p:&str|tx.query_row(sql,[p],|r|r.get::<_,bool>(0)).map_err(err);
  for asset in recordings{
   // A tts job only names the recording it was read from, and a preview goes with the recording. A transcript's source is named by its project
   // and its stt job, so an older version of the project (deflated, not searched) finds it too.
   if yes("SELECT EXISTS(SELECT 1 FROM voices WHERE instr(data,?1))",asset)?{continue}
   made.extend(kept_samples(asset).iter().map(|n|self.root.join("samples").join(n)));
   if yes("SELECT EXISTS(SELECT 1 FROM projects WHERE instr(data,?1)) OR EXISTS(SELECT 1 FROM jobs WHERE kind NOT IN ('tts','clone_preview') AND instr(data,?1))",asset)?{continue}
   let mut assets=vec![asset.clone()];
   {let mut q=tx.prepare("SELECT json_extract(data,'$.result.asset_id') FROM jobs WHERE kind='clone_preview' AND json_extract(data,'$.payload.asset_id')=?1").map_err(err)?;let r=q.query_map([asset],|r|r.get::<_,Option<String>>(0)).map_err(err)?;for a in r{assets.extend(a.map_err(err)?);}}
   tx.execute("DELETE FROM jobs WHERE kind='clone_preview' AND json_extract(data,'$.payload.asset_id')=?1",[asset]).map_err(err)?;
   // Two recordings can sound the same to the byte once cleaned: then another preview has the same file.
   for a in assets{if a!=*asset&&yes("SELECT EXISTS(SELECT 1 FROM jobs WHERE instr(data,?1)) OR EXISTS(SELECT 1 FROM projects WHERE instr(data,?1)) OR EXISTS(SELECT 1 FROM voices WHERE instr(data,?1))",&a)?{continue}
    if let Some(d)=tx.query_row("SELECT data FROM assets WHERE id=?1",[&a],|r|r.get::<_,String>(0)).optional().map_err(err)?{gone.extend(parse(d)?["path"].as_str().map(PathBuf::from));tx.execute("DELETE FROM assets WHERE id=?1",[&a]).map_err(err)?;}}
  }
  Ok((gone,made))
 }
 fn remove_files(&self,gone:&[PathBuf],made:&[PathBuf]){
  // The window may still have just played one: a short wait lets go of it. A file that stays is only a file nobody lists.
  // What was made of a recording goes last: a worker that is reading with it takes back what it writes once the recording is gone.
  for p in gone.iter().chain(made).filter(|p|p.starts_with(&self.root)){for _ in 0..10{match fs::remove_file(p){Err(e) if e.kind()!=std::io::ErrorKind::NotFound=>std::thread::sleep(std::time::Duration::from_millis(50)),_=>break}}}
 }
 /// Takes away the files of a recording that was deleted while they were being read; true when it was. Windows keeps an open file, so whoever had it
 /// open does this when it is done.
 pub fn remove_if_gone(&self,asset:&str,source:PathBuf,made:PathBuf)->Result<bool>{
  if self.db.lock().map_err(err)?.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=?1)",[asset],|r|r.get(0)).map_err(err)?{return Ok(false)}self.remove_files(&[source],&[made]);Ok(true)}
 /// Removes the files in `samples` that no voice reads from: those of a recording that was only tried, of one that was still being made or
 /// read when its voice was deleted, and what another version of the app worked out. A file that is needed after all is made again.
 pub fn sweep_samples(&self)->Result<()>{
  let keep:std::collections::HashSet<String>=self.list_voices()?.iter().flat_map(|v|recordings(v).iter().flat_map(|a|kept_samples(a)).chain(crate::fitted::file_name(v)).collect::<Vec<_>>()).collect();let used=|n:&str|keep.contains(n);
  for f in fs::read_dir(self.root.join("samples")).into_iter().flatten().flatten(){if !f.file_name().to_str().is_some_and(used){let _=fs::remove_file(f.path());}}
  Ok(())
 }
 pub fn settings(&self)->Result<Value>{let d=self.db.lock().map_err(err)?.query_row("SELECT data FROM settings WHERE key='app'",[],|r|r.get::<_,String>(0)).optional().map_err(err)?;d.map_or(Ok(json!({"dictionary":{}})),parse)}
 pub fn save_settings(&self,v:Value)->Result<Value>{
  let d=v["dictionary"].as_object().ok_or("INVALID_SETTINGS: dictionary")?;
  if d.len()>5000||d.iter().any(|(k,x)|k.is_empty()||k.len()>512||x.as_str().is_none_or(|x|x.len()>512)){return Err("INVALID_SETTINGS: dictionary".into())}
  // worker_engines is optional in the request and kept when absent, so a dictionary save never resets the engine choice.
  let old=self.settings()?;let engines=match v.get("worker_engines"){None=>old["worker_engines"].clone(),Some(e)=>{
   let m=e.as_object().filter(|m|m.iter().all(|(k,x)|crate::engine::OPS.contains(&k.as_str())&&matches!(x.as_str(),Some("auto"|"python")))).ok_or("INVALID_SETTINGS: worker_engines")?;
   for op in crate::engine::OPS{let (from,to)=(old["worker_engines"][op].as_str().unwrap_or("auto"),m.get(*op).and_then(Value::as_str).unwrap_or("auto"));if from!=to{crate::engine::log_change(&self.root,op,from,to);}}
   e.clone()}};
  let mut s=json!({"dictionary":d});if !engines.is_null(){s["worker_engines"]=engines;}
  // The reading key ("" is off), staying open in the background and starting with Windows: kept when absent, like the engines.
  if v["hotkey"].as_str().is_some_and(|k|!k.is_empty()&&crate::read::parse_hotkey(k).is_none())||!matches!(v["hotkey"],Value::Null|Value::String(_)){return Err("INVALID_SETTINGS: hotkey".into())}
  for k in ["background","autostart","keep_reader"]{if !matches!(v[k],Value::Null|Value::Bool(_)){return Err(format!("INVALID_SETTINGS: {k}"))}}
  for k in ["hotkey","background","autostart","keep_reader"]{let x=if v[k].is_null(){&old[k]}else{&v[k]};if !x.is_null(){s[k]=x.clone();}}
  self.db.lock().map_err(err)?.execute("INSERT INTO settings VALUES('app',?1) ON CONFLICT(key) DO UPDATE SET data=excluded.data",[s.to_string()]).map_err(err)?;Ok(s)
 }
}
