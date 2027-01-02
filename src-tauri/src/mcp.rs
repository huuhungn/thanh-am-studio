//! `vang-cli mcp`: the commands of `cli` as an MCP server on standard input and output, one JSON-RPC message per line. It answers both kinds of
//! client: those of revision 2026-07-28, which send their version with every request and need no handshake, and older ones, which start with
//! `initialize`. The fields the new revision adds to results are always sent; older clients ignore what they do not know.
use crate::{cli::{self,Control,Host,Source,Speak,Transcribe},cover,store::Result};
use serde_json::{json,Map,Value};
use std::{cell::Cell,collections::HashMap,io::{BufRead,Write},path::{Component,PathBuf,Prefix},sync::{atomic::{AtomicBool,Ordering},mpsc,Arc,Mutex,TryLockError},time::Duration};

const VERSION:&str="2026-07-28";
/// Revisions that start with `initialize`, the newest first.
const HANDSHAKE:&[&str]=&["2025-11-25","2025-06-18","2025-03-26","2024-11-05"];
const META_VERSION:&str="io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES:&str="io.modelcontextprotocol/clientCapabilities";
const INSTRUCTIONS:&str="Vang reads Vietnamese text into audio files and writes down Vietnamese recordings, offline on this computer's CPU. Paths must be absolute and on a drive of this computer. Each call loads its model first (some seconds) and calls run one after another, so put a long text into one call; ask for progress on long ones.";

fn tools()->Value{
 let path=|about:&str|json!({"type":"string","description":about});let overwrite=json!({"type":"boolean","default":false,"description":"Replace the output file when it exists; without it an existing file is an error."});
 let tool=|name:&str,about:&str,required:Value,properties:Value,reads:bool|json!({"name":name,"description":about,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},"annotations":{"readOnlyHint":reads,"openWorldHint":false}});
 json!([
  tool("list_voices","List the voices that can read: the built-in ones and the user's own from the app.",json!([]),json!({}),true),
  tool("speak_to_file","Read a Vietnamese text, or a .txt, .docx, .epub or .pdf file, into an audio file, or into a video that shows the words and lights each as it is read. Give either text or input_path. Lines like \"Lan: ...\" get a voice per speaker; headings become chapters in an .m4b and titles in an .mp4. A `warning` in the answer names passages that may say words too often or wrong, and says when the pack that compares readings is missing and how to get it.",json!(["output_path"]),json!({
   "text":{"type":"string","description":"The text to read. [nghỉ 0.5s] makes a pause."},"input_path":path("Absolute path of a .txt, .docx, .epub or .pdf file to read instead of text."),
   "output_path":path("Absolute path of the file to write: .wav, .mp3, .m4a, .m4b, .flac, .opus, or .mp4 for a video."),
   "shape":{"type":"string","enum":cli::SHAPES,"description":"Only for an .mp4: 9:16 for a phone (the default), 16:9 or 1:1."},
   "author":{"type":"string","maxLength":cover::MAX_AUTHOR,"description":"Only for an .m4b: who wrote it, at most 512 bytes of UTF-8. An .epub or .pdf brings its own."},
   "cover_path":path("Only for an .m4b: absolute path of a .jpg or .png picture. An .epub brings its own."),
   "voice":{"type":"string","description":"A voice id from list_voices; the default voice without it."},"speed":{"type":"number","minimum":0.5,"maximum":2,"default":1},
   "quick":{"type":"boolean","default":false,"description":"Read every sentence once. Otherwise it is read again until it sounds right, which takes many times as long."},"overwrite":overwrite}),false),
  tool("transcribe_file","Write down what is said in a Vietnamese audio or video file. Two recognisers listen when the model zipformer-vi is installed: `doubtful` in the answer then has the count of the words they are unsure of and the first 50 rows with them (row number, start_ms, count), which are not marked in the file, so have those places checked before you rely on them. `doubtful` is null when only one listened (`second_hearing` false): then nothing is known about doubtful words.",json!(["input_path","output_path"]),json!({
   "input_path":path("Absolute path of the recording."),"output_path":path("Absolute path of the file to write: .txt, or .srt or .vtt with times."),
   "speakers":{"type":"boolean","default":false,"description":"Tell the speakers apart; needs the diarization model."},"overwrite":overwrite}),false),
  tool("status","Say what is ready to use and which models are installed.",json!([]),json!({}),true)])
}

/// The arguments of a call, each checked for its type and none left unknown.
struct Args(Map<String,Value>);
impl Args{
 fn take(&mut self,name:&str,kind:&str,is:fn(&Value)->bool)->Result<Option<Value>>{match self.0.remove(name){None|Some(Value::Null)=>Ok(None),Some(v) if is(&v)=>Ok(Some(v)),Some(_)=>Err(format!("USAGE: {name} must be a {kind}"))}}
 fn text(&mut self,name:&str)->Result<Option<String>>{Ok(self.take(name,"string",Value::is_string)?.and_then(|v|v.as_str().map(str::to_string)))}
 /// Only a path on a drive: opening one on a network share (`\\host\share`) would send this user's Windows sign-in, and the file, to whatever host a prompt names.
 fn path(&mut self,name:&str)->Result<Option<PathBuf>>{self.text(name)?.map(|p|{let p=PathBuf::from(p);let drive=match p.components().next(){Some(Component::Prefix(x))=>matches!(x.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)),_=>cfg!(not(windows))};if drive&&p.is_absolute(){Ok(p)}else{Err(format!("USAGE: {name} must be an absolute path on a drive of this computer"))}}).transpose()}
 fn flag(&mut self,name:&str)->Result<bool>{Ok(self.take(name,"boolean",Value::is_boolean)?==Some(Value::Bool(true)))}
 fn end(self)->Result<()>{self.0.keys().next().map_or(Ok(()),|k|Err(format!("USAGE: unknown argument {k}")))}
}
fn required<T>(v:Option<T>,name:&str)->Result<T>{v.ok_or_else(||format!("USAGE: {name} is required"))}
fn call(host:&Host,name:&str,mut a:Args,ctl:&Control)->Result<Value>{match name{
 "speak_to_file"=>{let source=match (a.text("text")?,a.path("input_path")?){(Some(t),None)=>Source::Text(t),(None,Some(p))=>Source::File(p),_=>return Err("USAGE: give either text or input_path".into())};
  let s=Speak{source,output:required(a.path("output_path")?,"output_path")?,voice:a.text("voice")?,speed:a.take("speed","number",Value::is_number)?.and_then(|v|v.as_f64()).unwrap_or(1.0),shape:a.text("shape")?,author:a.text("author")?,cover:a.path("cover_path")?,quick:a.flag("quick")?,force:a.flag("overwrite")?};a.end()?;cli::speak(host,&s,ctl)},
 "transcribe_file"=>{let t=Transcribe{input:required(a.path("input_path")?,"input_path")?,output:required(a.path("output_path")?,"output_path")?,speakers:a.flag("speakers")?,force:a.flag("overwrite")?};a.end()?;cli::transcribe(host,&t,ctl)},
 "list_voices"=>{a.end()?;cli::voices(host)},
 _=>{a.end()?;Ok(cli::status(host))}}}

fn send(v:&Value){let mut out=std::io::stdout().lock();let _=writeln!(out,"{v}").and_then(|()|out.flush());}
fn refuse(id:&Value,code:i64,message:&str){send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}));}
fn answer(id:&Value,mut result:Value){result["resultType"]=json!("complete");send(&json!({"jsonrpc":"2.0","id":id,"result":result}));}
/// The outcome of a call; a tool that failed is a result the model can read, not a protocol error.
fn outcome(r:Result<Value>)->Value{match r{Ok(v)=>json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v,"isError":false}),Err(e)=>json!({"content":[{"type":"text","text":e}],"isError":true})}}

/// The calls that run or wait, by their JSON id: whether each needs a model, what tells it to stop, and whether the client cancelled it and waits for no answer.
type Running=Mutex<HashMap<String,(bool,Arc<AtomicBool>,bool)>>;
/// Serves until standard input ends or `stopped`. Either way the calls that need a model are stopped and cleaned up first, and every call is answered.
/// Five seconds after the end of standard input the process ends whatever still runs; the workers end with it and the next start deletes its folder.
pub fn serve(host:&Host,stopped:&dyn Fn()->bool)->Result<()>{
 let (tx,lines)=mpsc::channel();
 std::thread::spawn(move||{let mut input=std::io::stdin().lock();loop{let mut line=Vec::new();match input.read_until(b'\n',&mut line){Ok(0)|Err(_)=>break,Ok(_)=>if tx.send(line).is_err(){break}}}drop(tx);std::thread::sleep(Duration::from_secs(5));std::process::exit(0)});
 let (running,engine)=(Running::default(),Mutex::new(()));
 std::thread::scope(|s|{
  loop{match lines.recv_timeout(Duration::from_millis(200)){
   Ok(line)=>{if line.iter().all(u8::is_ascii_whitespace){continue}match serde_json::from_slice::<Value>(&line){Err(_)=>refuse(&Value::Null,-32700,"Parse error"),Ok(m)=>handle(s,host,&running,&engine,m)}},
   Err(mpsc::RecvTimeoutError::Timeout)=>if stopped(){break},Err(_)=>break}}
  for (_,flag,_) in running.lock().unwrap().values().filter(|c|c.0){flag.store(true,Ordering::Relaxed);}
 });
 Ok(())
}
fn handle<'s>(s:&'s std::thread::Scope<'s,'_>,host:&'s Host,running:&'s Running,engine:&'s Mutex<()>,m:Value){
 let (id,params)=(m["id"].clone(),m["params"].clone());
 let Some(method)=m["method"].as_str().filter(|_|m["jsonrpc"]=="2.0") else{if m.get("result").is_none()&&m.get("error").is_none(){refuse(&if id.is_string()||id.is_number(){id}else{Value::Null},-32600,"Invalid Request: one JSON-RPC 2.0 message per line");}return};
 if m.get("id").is_none(){if method=="notifications/cancelled"{if let Some((_,flag,cancelled))=running.lock().unwrap().get_mut(&params["requestId"].to_string()){*cancelled=true;flag.store(true,Ordering::Relaxed);}}return}
 if !id.is_string()&&!id.is_number(){return refuse(&Value::Null,-32600,"Invalid Request: the id must be a string or a number")}
 let meta=&params["_meta"];
 if method!="initialize"{match &meta[META_VERSION]{
  Value::Null=>if method=="server/discover"{return refuse(&id,-32602,&format!("Invalid params: _meta needs {META_VERSION}"))},
  v if v!=VERSION=>return send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32022,"message":"Unsupported protocol version","data":{"supported":[VERSION],"requested":v}}})),
  _=>if !meta[META_CAPABILITIES].is_object(){return refuse(&id,-32602,&format!("Invalid params: _meta needs {META_CAPABILITIES}"))}}}
 let info=json!({"name":"vang","version":env!("CARGO_PKG_VERSION")});
 match method{
  "initialize"=>{let version=HANDSHAKE.iter().find(|v|params["protocolVersion"]==**v).unwrap_or(&HANDSHAKE[0]);answer(&id,json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":info,"instructions":INSTRUCTIONS}))},
  "server/discover"=>answer(&id,json!({"supportedVersions":[VERSION],"capabilities":{"tools":{}},"instructions":INSTRUCTIONS,"ttlMs":3_600_000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":info}})),
  "ping"=>answer(&id,json!({})),
  "tools/list"=>answer(&id,json!({"tools":tools(),"ttlMs":3_600_000,"cacheScope":"public"})),
  "tools/call"=>{
   let name=params["name"].as_str().unwrap_or("").to_string();if !tools().as_array().unwrap().iter().any(|t|t["name"]==name){return refuse(&id,-32602,&format!("Unknown tool: {name}"))}
   let args=match &params["arguments"]{Value::Null=>Map::new(),Value::Object(o)=>o.clone(),_=>return refuse(&id,-32602,"Invalid params: arguments must be an object")};
   let heavy=name.ends_with("_file");let key=id.to_string();let stop=Arc::new(AtomicBool::new(false));{let mut r=running.lock().unwrap();if r.contains_key(&key){return refuse(&id,-32600,"Invalid Request: this id is in use")}r.insert(key.clone(),(heavy,stop.clone(),false));}
   let token=meta["progressToken"].clone();
   s.spawn(move||{
    let stopped=||stop.load(Ordering::Relaxed);let last=Cell::new(0.0);
    let progress=|p:f64|if !token.is_null()&&!stopped()&&p>=last.get()+0.01{last.set(p);send(&json!({"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":token,"progress":p,"total":1}}));};
    let ctl=Control{stopped:&stopped,progress:&progress};
    // The two that need a model take turns: each is a process that wants the whole CPU and gigabytes of memory.
    let work=||{let _turn=if heavy{loop{match engine.try_lock(){Ok(g)=>break Some(g),Err(TryLockError::Poisoned(g))=>break Some(g.into_inner()),Err(TryLockError::WouldBlock)=>{}}if stopped(){return Err("CANCELLED".into())}std::thread::sleep(Duration::from_millis(100));}}else{None};call(host,&name,Args(args),&ctl)};
    let r=std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_|Err("FAILED: vang-cli hit a bug; standard error has the details".into()));
    // The id is free before its answer is out, and a cancelled call has none.
    let cancelled=running.lock().unwrap().remove(&key).is_some_and(|c|c.2);if !cancelled{answer(&id,outcome(r));}
   });}
  _=>refuse(&id,-32601,&format!("Method not found: {method}"))
 }
}
