//! `vang-cli` as a program: the real binary next to fake workers, with its own temp folder and app data. This test binary is the fake worker (see
//! tests/engine.rs), so it is built with `harness = false`. The fake reads each text as a file holding that text and renders by joining them.
use serde_json::{json,Value};
use std::{fs,io::{BufRead,BufReader,Read,Write},path::{Path,PathBuf},process::{Child,ChildStdin,Command,Output,Stdio},sync::mpsc,thread,time::{Duration,Instant}};
use vang::store::Store;

// ---- the fake worker -------------------------------------------------------------------------------------------------------------------
fn worker(exe:&Path){
 let mut line=String::new();std::io::stdin().lock().read_line(&mut line).unwrap();let req:Value=serde_json::from_str(&line).unwrap();let (id,p)=(req["id"].clone(),&req["payload"]);
 let emit=|mut e:Value|{e["protocol"]=json!(1);e["id"]=id.clone();println!("{e}");let _=std::io::stdout().flush();};
 let out=PathBuf::from(req["output_dir"].as_str().unwrap());let mut calls=fs::OpenOptions::new().create(true).append(true).open(exe.with_file_name("calls.jsonl")).unwrap();writeln!(calls,"{req}").unwrap();
 let read=|p:&Value|fs::read_to_string(p.as_str().unwrap()).unwrap();
 // "chờ" waits until it is killed, "hỏng" is a text the engine refuses, "lặp" one it still doubts after it read it again.
 let react=|text:&str|{if text.contains("chờ"){fs::write(exe.with_file_name("waiting"),"").unwrap();thread::sleep(Duration::from_secs(120));}text.contains("hỏng")};
 let refused=|e:&str|{emit(json!({"event":"error","code":"INVALID_TEXT","message":e}));std::process::exit(1)};
 match req["operation"].as_str().unwrap(){
  "tts"=>{for (i,item) in p["items"].as_array().unwrap().iter().enumerate(){let text=item["text"].as_str().unwrap();emit(json!({"event":"progress","progress":0.5,"message":"x"}));
    if react(text){emit(json!({"event":"item","index":i,"error":{"code":"INVALID_TEXT","message":"không đọc được"}}));continue}
    let f=out.join(item["output_name"].as_str().unwrap());fs::write(&f,format!("{}|{}|{}\n",item["voice_id"].as_str().unwrap_or(if item["reference_path"].is_string(){"own"}else{"-"}),item["speed"],text)).unwrap();emit(json!({"event":"item","index":i,"result":{"path":f,"duration_ms":1000,"sample_rate":48000,"doubtful":text.contains("lặp").then(||json!([text]))}}));}
   emit(json!({"event":"result","result":{}}));}
  "render"=>{let f=out.join(format!("out.{}",p["format"].as_str().unwrap()));let mut text:String=p["clips"].as_array().unwrap().iter().map(|c|read(&c["path"])).collect();if p["format"]=="m4b"{text+=&json!({"title":p["title"],"chapters":p["chapters"],"author":p["author"],"cover":p["cover_path"].as_str().map(|c|fs::read(c).unwrap().len())}).to_string();}
   if p["format"]=="mp4"{text+=&json!({"title":p["title"],"chapters":p["chapters"],"video":p["video"],"words":p["clips"].as_array().unwrap().iter().map(|c|&c["words"]).collect::<Vec<_>>()}).to_string();}
   fs::write(&f,text).unwrap();emit(json!({"event":"result","result":{"path":f,"duration_ms":2500,"sample_rate":48000}}));}
  "stt"=>{let text=read(&p["input_path"]);if react(&text){refused("x")}/* what is behind a bar are its doubtful words */let (text,doubt)=text.split_once('|').map_or((text.clone(),vec![]),|(t,d)|(t.to_string(),d.split(' ').collect()));
   let two=p["diarize_model_path"].is_string();emit(json!({"event":"result","result":{"segments":if text.is_empty(){json!([])}else{json!([{"start":0.0,"end":1.25,"text":text,"doubt":doubt,"speaker":if two{json!(0)}else{Value::Null}},{"start":1.25,"end":2.0,"text":"Hết.","speaker":if two{json!(1)}else{Value::Null}}])}}}));}
  "download"=>{let d=PathBuf::from(req["models_dir"].as_str().unwrap()).join(p["model_id"].as_str().unwrap());fs::create_dir_all(&d).unwrap();fs::write(d.join("installed.json"),"{}").unwrap();emit(json!({"event":"result","result":{"model_id":p["model_id"]}}));}
  other=>panic!("{other}")}
}

// ---- the harness -----------------------------------------------------------------------------------------------------------------------
struct Env{dir:tempfile::TempDir}
fn setup(models:&[&str])->Env{
 let dir=tempfile::Builder::new().prefix("vang cli ế ").tempdir().unwrap();let res=dir.path().join("res");
 for d in ["res/worker","res/runtime/ffmpeg","local","temp","work"]{fs::create_dir_all(dir.path().join(d)).unwrap();}
 for f in ["models.json","voices.json"]{fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker").join(f),res.join("worker").join(f)).unwrap();}
 for f in ["worker/main.py","runtime/ffmpeg/ffmpeg.exe"]{fs::write(res.join(f),"").unwrap();}
 fs::copy(std::env::current_exe().unwrap(),res.join("worker/vang-worker.exe")).unwrap();fs::copy(env!("CARGO_BIN_EXE_vang-cli"),res.join("vang-cli.exe")).unwrap();
 let e=Env{dir};for m in models{let d=e.data().join("models").join(m);fs::create_dir_all(&d).unwrap();fs::write(d.join("installed.json"),"{}").unwrap();}e
}
impl Env{
 fn at(&self,p:&str)->PathBuf{self.dir.path().join(p)}
 fn data(&self)->PathBuf{self.at("local/studio.thanham.desktop")}
 fn command(&self,args:&[&str])->Command{let mut c=Command::new(self.at("res/vang-cli.exe"));c.args(args).current_dir(self.at("work")).env("LOCALAPPDATA",self.at("local")).env("TEMP",self.at("temp")).env("TMP",self.at("temp")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());c}
 fn run(&self,args:&[&str])->(i32,String,String){text(self.command(args).output().unwrap())}
 fn piped(&self,args:&[&str],input:&[u8])->(i32,String,String){let mut c=self.command(args).stdin(Stdio::piped()).spawn().unwrap();c.stdin.take().unwrap().write_all(input).unwrap();text(c.wait_with_output().unwrap())}
 fn json(&self,args:&[&str])->Value{let (code,out,err)=self.run(&[args,&["--json"]].concat());assert_eq!(code,0,"{err}");serde_json::from_str(&out).unwrap()}
 fn read(&self,p:&str)->String{fs::read_to_string(self.at("work").join(p)).unwrap()}
 fn files(&self)->Vec<String>{let mut l:Vec<String>=fs::read_dir(self.at("work")).unwrap().map(|e|e.unwrap().file_name().into_string().unwrap()).collect();l.sort();l}
 fn calls(&self)->Vec<Value>{fs::read_to_string(self.at("res/worker/calls.jsonl")).unwrap_or_default().lines().map(|l|serde_json::from_str(l).unwrap()).collect()}
 fn private(&self)->usize{fs::read_dir(self.at("temp/vang-cli")).map_or(0,|d|d.count())}
 fn wait_for_worker(&self){until(||self.at("res/worker/waiting").exists());fs::remove_file(self.at("res/worker/waiting")).unwrap();}
}
fn text(o:Output)->(i32,String,String){(o.status.code().unwrap(),String::from_utf8(o.stdout).unwrap(),String::from_utf8(o.stderr).unwrap())}
fn until(mut done:impl FnMut()->bool){let t=Instant::now();while !done(){assert!(t.elapsed()<Duration::from_secs(30),"timed out");thread::sleep(Duration::from_millis(20));}}
/// Every file below `dir` with its bytes.
fn tree(dir:&Path)->Vec<(PathBuf,Vec<u8>)>{let mut all=Vec::new();for e in fs::read_dir(dir).unwrap(){let p=e.unwrap().path();if p.is_dir(){all.extend(tree(&p));}else{let b=fs::read(&p).unwrap();all.push((p,b));}}all.sort();all}

struct Mcp{child:Child,input:Option<ChildStdin>,lines:mpsc::Receiver<Value>}
impl Mcp{
 fn start(e:&Env)->Self{let mut child=e.command(&["mcp"]).stdin(Stdio::piped()).spawn().unwrap();let (tx,lines)=mpsc::channel();let out=child.stdout.take().unwrap();
  thread::spawn(move||for l in BufReader::new(out).lines(){let l=l.unwrap();if tx.send(serde_json::from_str(&l).unwrap_or_else(|_|panic!("not JSON on stdout: {l}"))).is_err(){break}});let input=child.stdin.take();Self{child,input,lines}}
 fn raw(&mut self,line:&str){writeln!(self.input.as_mut().unwrap(),"{line}").unwrap();}
 fn send(&mut self,v:Value){self.raw(&v.to_string());}
 fn next(&self)->Value{self.lines.recv_timeout(Duration::from_secs(30)).unwrap()}
 fn ask(&mut self,id:u64,method:&str,params:Value)->Value{self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));let r=self.next();assert_eq!((r["id"].as_u64(),&r["jsonrpc"]),(Some(id),&json!("2.0")),"{r}");r}
 fn tool(&mut self,id:u64,name:&str,args:Value)->Value{self.ask(id,"tools/call",json!({"name":name,"arguments":args}))["result"].clone()}
 fn end(mut self)->Vec<Value>{drop(self.input.take());until(||self.child.try_wait().unwrap().is_some());let mut err=String::new();self.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();assert_eq!((self.child.wait().unwrap().code(),err.as_str()),(Some(0),""));self.lines.iter().collect()}
}

// ---- the tests -------------------------------------------------------------------------------------------------------------------------
fn wrong_arguments_exit_with_2_and_say_why(){
 let e=setup(&["vieneu-v3","whisper-small"]);fs::write(e.at("work/a.txt"),"Xin chào.").unwrap();
 for (args,why) in [(&["dance"][..],"unknown command"),(&["speak","x"],"-o OUT"),(&["speak","-o","a.wav"],"TEXT"),(&["speak","xin","chào","-o","a.wav"],"in quotes"),(&["speak","x","--file","a.txt","-o","a.wav"],"TEXT"),(&["speak","x","-o"],"needs a value"),(&["speak","x","-o","a.ogg"],".wav, .mp3"),
  (&["speak","x","-o","none/a.wav"],"does not exist"),(&["speak","x","-o","new.txt:evil.wav"],"a file name"),(&["speak","x","-o","a?.wav"],"a file name"),(&["transcribe","a.txt","-o","a|b.srt"],"a file name"),(&["speak","x","-o","a.wav","--speed","3"],"0.5 to 2"),(&["speak","x","-o","a.wav","--speed","fast"],"0.5 to 2"),(&["speak","x","-o","a.wav","--volume","3"],"unknown option --volume"),(&["speak","x","-o","a.wav","--voice","Nobody"],"VOICE_NOT_FOUND"),
  (&["transcribe","-o","a.srt"],"one recording"),(&["transcribe","a.txt","-o","a.wav"],".txt, .srt, .vtt"),(&["voices","x"],"unexpected"),(&["models","remove","x"],"models install"),(&["models","install","gpt"],"INVALID_MODEL"),(&["models","install","diarization"],"--accept-license"),(&["mcp","x"],"unexpected")]{
  let (code,out,err)=e.run(args);assert!(code==2&&out.is_empty()&&err.starts_with("error: ")&&err.contains(why),"{args:?}: {code} {out} {err}");}
 let (code,out,err)=e.run(&["speak","-o","a.wav","--json"]);let v:Value=serde_json::from_str(&out).unwrap();assert!(code==2&&v["error"]["code"]=="USAGE"&&err.starts_with("error: USAGE"),"{out} {err}");
 let (code,out,err)=e.run(&[]);assert!(code==2&&out.is_empty()&&err.contains("vang-cli speak"));
 for args in [&["--help"][..],&["help"],&["speak","-h"]]{let (code,out,err)=e.run(args);assert!(code==0&&err.is_empty()&&out.contains("vang-cli mcp"));}
 assert_eq!(e.run(&["--version"]),(0,concat!("vang-cli ",env!("CARGO_PKG_VERSION"),"\n").into(),String::new()));
 for (args,exit,why) in [(&["speak","--file","b.txt","-o","a.wav"][..],5,"INPUT_MISSING"),(&["speak","--file","a.srt","-o","a.wav"],5,"UNSUPPORTED_TEXT"),(&["speak","… ❦","-o","a.wav"],5,"NO_TEXT"),(&["transcribe","b.wav","-o","a.srt"],5,"INPUT_MISSING"),(&["transcribe","a.txt","-o","a.srt"],5,"UNSUPPORTED_MEDIA"),(&["transcribe","a.txt","-o","a.srt","--speakers"],4,"diarization")]{
  let (code,_,err)=e.run(args);assert!(code==exit&&err.contains(why),"{args:?}: {code} {err}");}
 let (code,_,err)=e.piped(&["speak","-","-o","a.wav"],b"xin ch\xe0o");assert!(code==5&&err.contains("UTF8_REQUIRED"),"{err}");
 assert_eq!((e.files(),e.calls().len(),e.private()),(vec!["a.txt".to_string()],0,0));
 let bare=setup(&[]);let (code,_,err)=bare.run(&["speak","x","-o","a.wav"]);assert!(code==4&&err.contains("vang-cli models install vieneu-v3"),"{err}");
 assert_eq!(bare.json(&["status"])["ready"],json!({"speak":false,"transcribe":false,"speakers":false}));assert!(!bare.data().exists());
}
fn a_text_becomes_the_audio_the_app_would_make(){
 let e=setup(&["vieneu-v3"]);
 let r=e.json(&["speak","Giá 25.000đ. [nghỉ 1s]","-o","giọng đọc.mp3","--voice","TRÚC LY","--speed","1.25"]);assert_eq!(e.read("giọng đọc.mp3"),"Trúc Ly|1.25|Giá 25.000 đồng. [nghỉ 1s]\n");
 assert_eq!(r,json!({"output":e.at("work").join("giọng đọc.mp3"),"duration_ms":2500,"segments":1,"chapters":0,"voices":[{"speaker":"Người dẫn","voice":"Trúc Ly"}],"warning":null}));
 let (code,out,err)=e.run(&["speak","Một.\n\nĐọc lặp, lặp, lặp!","-o","lặp.wav"]);assert_eq!((code,err.contains("warning: words may be repeated in the passage from 0:01;")),(0,true),"{out}{err}");fs::remove_file(e.at("work").join("lặp.wav")).unwrap();
 // Standard input with a byte order mark; a cast gets one voice each.
 let (code,out,err)=e.piped(&["speak","-","-o","b.wav"],"\u{feff}Lan: Chào anh.\r\nNam: Chào em.\r\nLan: Đi nhé.".as_bytes());assert_eq!((code,out.trim_end().ends_with("b.wav (2.5 s)")),(0,true),"{out}{err}");assert!(err.ends_with("100%\n"),"{err}");
 let lines=e.read("b.wav");let voice:Vec<&str>=lines.lines().map(|l|l.split('|').next().unwrap()).collect();assert!(voice[0]=="-"&&voice[1]!="-"&&voice[2]=="-","{lines}");
 assert!(e.calls().iter().all(|c|Path::new(c["models_dir"].as_str().unwrap())==e.data().join("models")));assert_eq!((e.private(),e.files().len()),(0,2));
}
fn documents_keep_their_chapters(){
 let e=setup(&["vieneu-v3"]);let book=|format:&str|format!("sách.{format}");
 let xhtml=|t:&str,b:&str|format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><h1>{t}</h1><p>{b}</p></body></html>");
 fs::write(e.at("work/sách.epub"),common::zip_parts(&[("mimetype",b"application/epub+zip",false),("META-INF/container.xml",br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="b.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,true),
  ("b.opf",br#"<package xmlns="http://www.idpf.org/2007/opf"><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#,true),
  ("a.xhtml",xhtml("Mở đầu","Lan: một.").as_bytes(),true),("b.xhtml",xhtml("Kết","Nam: hai.").as_bytes(),true)])).unwrap();
 let r=e.json(&["speak","--file",&book("epub"),"-o",&book("m4b")]);assert_eq!((&r["chapters"],r["voices"].as_array().unwrap().len()),(&json!(2),1),"{r}");
 let made=e.read(&book("m4b"));let marks:Value=serde_json::from_str(made.lines().last().unwrap()).unwrap();assert_eq!((&marks["title"],&marks["chapters"][0]["title"],&marks["chapters"][1]["title"]),(&json!("sách"),&json!("Mở đầu"),&json!("Kết")),"{made}");assert!(made.contains("Lan: một.")&&made.contains("Nam: hai."),"{made}");
 fs::write(e.at("work/thư.docx"),common::zip_parts(&[("word/document.xml","<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Kính gửi anh.</w:t></w:r></w:p></w:body></w:document>".as_bytes(),true)])).unwrap();
 e.json(&["speak","--file","thư.docx","-o","thư.flac"]);assert_eq!(e.read("thư.flac"),"-|1.0|Kính gửi anh.\n");
 fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/book.pdf"),e.at("work/Truyện.pdf")).unwrap();
 let r=e.json(&["speak","--file","Truyện.pdf","-o","Truyện.m4b"]);assert_eq!(r["chapters"],2,"{r}");let made=e.read("Truyện.m4b");let marks:Value=serde_json::from_str(made.lines().last().unwrap()).unwrap();assert_eq!((&marks["title"],&marks["chapters"][1]["title"]),(&json!("Truyện"),&json!("Chương 2")),"{made}");
 // A video has the words with their times and a title: the chapters, else the name of the file, and none for a text of its own.
 let video=|args:&[&str]|{e.json(&[args,&["-o","v.mp4","--force"]].concat());let made=e.read("v.mp4");serde_json::from_str::<Value>(made.lines().last().unwrap()).unwrap()};
 let v=video(&["speak","--file",&book("epub")]);assert_eq!((&v["video"],v["chapters"].as_array().unwrap().len()),(&json!("9:16"),2),"{v}");
 let v=video(&["speak","--file","thư.docx","--shape","1:1"]);assert_eq!((&v["video"],&v["title"],&v["chapters"]),(&json!("1:1"),&json!("thư"),&json!([])));
 assert_eq!(v["words"],json!([[{"text":"Kính","start_ms":0},{"text":" "},{"text":"gửi","start_ms":333},{"text":" "},{"text":"anh","start_ms":667},{"text":"."}]]));
 let v=video(&["speak","Đầu.\n[P1] Một."]);assert_eq!((&v["title"],&v["chapters"]),(&Value::Null,&json!([{"index":1,"title":"P1"}])));
 for bad in [&["-o","x.mp4","--shape","4:3"][..],&["-o","x.wav","--shape","1:1"]]{let (code,_,err)=e.run(&[&["speak","a"],bad].concat());assert!(code==2&&err.contains("USAGE"),"{err}");}
}
/// The pictures need a real FFmpeg (`VANG_FFMPEG`); without one only the author is looked at.
fn an_audiobook_gets_its_author_and_cover(){
 let e=setup(&["vieneu-v3"]);let real=std::env::var_os("VANG_FFMPEG").filter(|f|Path::new(f).is_file());let png=e.at("work/bìa.png");
 if let Some(f)=&real{for d in fs::read_dir(Path::new(f).parent().unwrap()).unwrap().map(|d|d.unwrap()){fs::copy(d.path(),e.at("res/runtime/ffmpeg").join(d.file_name())).unwrap();}assert!(Command::new(f).args(["-v","error","-f","lavfi","-i","testsrc=s=90x120","-frames:v","1"]).arg(&png).output().unwrap().status.success());}else{println!("  no FFmpeg, covers skipped");fs::write(&png,"").unwrap();}
 let picture=fs::read(&png).unwrap();let epub=|cover:&[u8]|fs::write(e.at("work/a.epub"),common::zip_parts(&[("META-INF/container.xml",br#"<container><rootfiles><rootfile full-path="b.opf"/></rootfiles></container>"#,true),
  ("b.opf","<package xmlns:dc=\"d\"><metadata><dc:title>Dế Mèn: phiêu lưu ký</dc:title><dc:creator>Tô Hoài</dc:creator></metadata><manifest><item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/><item id=\"c\" href=\"c.png\" media-type=\"image/png\" properties=\"cover-image\"/></manifest><spine><itemref idref=\"a\"/></spine></package>".as_bytes(),true),
  ("a.xhtml","<html><body><p>Một.</p></body></html>".as_bytes(),true),("c.png",cover,false)])).unwrap();epub(&picture);
 let made=|args:&[&str]|{e.json(&[&["speak"],args,&["-o","a.m4b","--force"]].concat());let made=e.read("a.m4b");let v:Value=serde_json::from_str(made.lines().last().unwrap()).unwrap();(v["author"].clone(),v["cover"].is_u64())};let has=real.is_some();
 assert_eq!(made(&["Một."]),(Value::Null,false));assert_eq!(made(&["Một.","--author"," Nam  Cao; #1 "]),(json!("Nam Cao; #1"),false));
 assert_eq!(made(&["--file","a.epub"]),(json!("Tô Hoài"),has));assert_eq!(made(&["--file","a.epub","--author","Nam Cao"]),(json!("Nam Cao"),has));
 // The book is called what it calls itself; a text file, by its own name.
 let title=|args:&[&str]|{e.json(&[&["speak"],args,&["-o","a.m4b","--force"]].concat());let made=e.read("a.m4b");let v:Value=serde_json::from_str(made.lines().last().unwrap()).unwrap();v["title"].clone()};
 fs::write(e.at("work/Bến sông.txt"),"Một.").unwrap();assert_eq!((title(&["--file","a.epub"]),title(&["--file","Bến sông.txt"])),(json!("Dế Mèn: phiêu lưu ký"),json!("Bến sông")));
 // A picture in the book that cannot be read is left out; one that is asked for is an error before any work.
 epub(b"no picture");assert_eq!(made(&["--file","a.epub"]),(json!("Tô Hoài"),false));if has{assert_eq!(made(&["--file","a.epub","--cover","bìa.png"]),(json!("Tô Hoài"),true));}
 let calls=e.calls().len();fs::write(e.at("work/chữ.jpg"),"chữ").unwrap();let long="x".repeat(513);
 for (args,exit,why) in [(&["-o","b.m4b","--cover","chữ.jpg"][..],5,"INVALID_COVER"),(&["-o","b.m4b","--cover","none.jpg"],5,"INPUT_MISSING"),(&["-o","b.m4b","--author"," "],2,"author is a name"),(&["-o","b.m4b","--author",&long],2,"author is a name"),(&["-o","b.m4a","--author","A"],2,"only an .m4b"),(&["-o","b.mp4","--cover","bìa.png"],2,"only an .m4b")]{
  let (code,_,err)=e.run(&[&["speak","Một."],args].concat());assert!(code==exit&&err.contains(why),"{args:?}: {code} {err}");}
 let mut m=Mcp::start(&e);let out=e.at("work/c.m4b");let bad=|m:&mut Mcp,args:Value|m.tool(1,"speak_to_file",args)["content"][0]["text"].as_str().unwrap().to_string();
 assert!(bad(&mut m,json!({"text":"Một.","output_path":out,"cover_path":r"\\127.0.0.1\none\a.jpg"})).contains("on a drive of this computer"));assert!(bad(&mut m,json!({"text":"Một.","output_path":out,"cover_path":e.at("work/chữ.jpg")})).contains("INVALID_COVER"));assert!(bad(&mut m,json!({"text":"Một.","output_path":e.at("work/c.wav"),"author":"A"})).contains("only an .m4b"));
 assert_eq!((e.calls().len(),out.exists()),(calls,false));
 if has{let r=m.tool(2,"speak_to_file",json!({"text":"Một.","output_path":out,"author":"Nam Cao","cover_path":png}));assert_eq!(r["isError"],false,"{r}");let made=e.read("c.m4b");assert!(made.contains(r#""author":"Nam Cao""#)&&!made.contains(r#""cover":null"#),"{made}");}
 assert!(m.end().is_empty());assert_eq!(e.private(),0);
}
/// 3 GB of spaces in a file of some kilobytes. The process that reads it is stopped at its limit; this one goes on and says why.
fn a_pdf_that_asks_for_too_much_is_refused(){
 use miniz_oxide::{deflate::{compress_to_vec_zlib,core::CompressorOxide,stream::deflate},MZFlush};
 let e=setup(&["vieneu-v3"]);let (mut z,spaces)=(CompressorOxide::default(),vec![b' ';1<<20]);let mut pack=|flush|{let mut out=vec![0;1<<16];let r=deflate(&mut z,&spaces,&mut out,flush);r.status.unwrap();assert_eq!(r.bytes_consumed,spaces.len());out.truncate(r.bytes_written);out};
 // From the second on, every block is the same, so one is enough.
 let mut stream=pack(MZFlush::Sync);let block=pack(MZFlush::Sync);assert_eq!(block,pack(MZFlush::Sync));for _ in 0..3000{stream.extend(&block);}stream.extend(pack(MZFlush::Finish));
 let stream=compress_to_vec_zlib(&stream,6);let mut pdf=format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]/Contents 4 0 R/Resources<<>>>>endobj\n4 0 obj<</Length {}/Filter[/FlateDecode/FlateDecode]>>stream\n",stream.len()).into_bytes();
 pdf.extend(&stream);pdf.extend(b"\nendstream endobj\ntrailer<</Size 5/Root 1 0 R>>\n%%EOF");assert!(pdf.len()<100_000,"{}",pdf.len());fs::write(e.at("work/a.pdf"),pdf).unwrap();
 let (code,_,err)=e.run(&["speak","--file","a.pdf","-o","a.wav"]);assert!(code==5&&err.contains("PDF_TOO_HEAVY"),"{code} {err}");assert_eq!((e.files().len(),e.private()),(1,0));
}
fn a_recording_becomes_the_text_the_app_would_save(){
 let e=setup(&["whisper-small","diarization"]);fs::write(e.at("work/a.wav"),"Xin chào.").unwrap();
 let r=e.json(&["transcribe","a.wav","-o","a.srt"]);assert_eq!((&r["model"],&r["rows"],&r["speakers"]),(&json!("whisper-small"),&json!(2),&Value::Null));
 assert_eq!(e.read("a.srt"),"1\n00:00:00,000 --> 00:00:01,250\nXin chào.\n\n2\n00:00:01,250 --> 00:00:02,000\nHết.\n");
 assert_eq!(e.json(&["transcribe","a.wav","-o","a.txt","--speakers"])["speakers"],2);assert_eq!(e.read("a.txt"),"Người 1: Xin chào.\n\nNgười 2: Hết.");
 // One recogniser alone says nothing about doubtful words; two name them, and the file stays clean.
 assert_eq!((&r["second_hearing"],&r["doubtful"]),(&json!(false),&Value::Null));
 let d=setup(&["whisper-small","zipformer-vi"]);fs::write(d.at("work/a.wav"),"Xin chào ba.|chào ba").unwrap();fs::write(d.at("work/c.wav"),"Xin chào.").unwrap();
 let r=d.json(&["transcribe","a.wav","-o","a.srt"]);assert_eq!((&r["second_hearing"],&r["doubtful"]),(&json!(true),&json!({"count":2,"rows":[{"row":1,"start_ms":0,"count":2}]})));assert!(d.read("a.srt").contains("\nXin chào ba.\n"));
 let (code,_,err)=d.run(&["transcribe","a.wav","-o","a.txt"]);assert!(code==0&&err.contains("doubtful words: 2; listen again at 0:00"),"{err}");assert!(!err.contains("chào"),"what was said stays in the file: {err}");
 assert_eq!(d.json(&["transcribe","c.wav","-o","c.srt"])["doubtful"],json!({"count":0,"rows":[]}));assert!(!d.run(&["transcribe","c.wav","-o","c.txt"]).2.contains("doubtful"));
 fs::write(e.at("work/b.wav"),"").unwrap();let (code,_,err)=e.run(&["transcribe","b.wav","-o","b.vtt"]);assert!(code==1&&err.contains("NO_SPEECH"),"{err}");assert_eq!(e.private(),0);
}
fn an_existing_output_stays_and_a_failure_leaves_nothing(){
 let e=setup(&["vieneu-v3"]);fs::write(e.at("work/a.wav"),"cũ").unwrap();
 let (code,_,err)=e.run(&["speak","Chào.","-o","a.wav"]);assert!(code==3&&err.contains("OUTPUT_EXISTS")&&err.contains("--force"));assert_eq!((e.read("a.wav").as_str(),e.calls().len()),("cũ",0));
 let (code,_,err)=e.run(&["speak","Lan: Chào.\nNam: Câu hỏng.","-o","a.wav","--force"]);assert!(code==1&&err.contains("INVALID_TEXT: không đọc được"),"{err}");assert_eq!(e.read("a.wav"),"cũ");
 e.json(&["speak","Chào.","-o","a.wav","--force"]);assert_eq!((e.read("a.wav").as_str(),e.files().len(),e.private()),("-|1.0|Chào.\n",1,0));
}
/// What only shows at the end of the work would waste all of it.
#[cfg(windows)] fn an_output_that_cannot_be_written_is_refused_before_the_work(){
 let e=setup(&["vieneu-v3","whisper-small"]);fs::write(e.at("work/a.mp3"),"Xin chào.").unwrap();fs::create_dir(e.at("work/shut")).unwrap();let everyone="*S-1-1-0";
 let acl=|args:&[&str]|assert!(Command::new("icacls").arg(e.at("work/shut")).args(args).output().unwrap().status.success());acl(&["/deny",&format!("{everyone}:(WD,AD)")]);
 for args in [["speak","Chào.","-o","shut/a.wav"],["transcribe","a.mp3","-o","shut/a.srt"]]{let (code,_,err)=e.run(&args);assert!(code==1&&err.contains("OUTPUT_FAILED"),"{code} {err}");}
 acl(&["/remove:d",everyone]);
 // One that is replaced: held by another program.
 fs::write(e.at("work/b.wav"),"cũ").unwrap();{use std::os::windows::fs::OpenOptionsExt;let _held=fs::OpenOptions::new().read(true).share_mode(1).open(e.at("work/b.wav")).unwrap();let (code,_,err)=e.run(&["speak","Chào.","-o","b.wav","--force"]);assert!(code==1&&err.contains("OUTPUT_FAILED"),"{code} {err}");}
 let read_only=|on:bool|{let mut p=fs::metadata(e.at("work/b.wav")).unwrap().permissions();p.set_readonly(on);fs::set_permissions(e.at("work/b.wav"),p).unwrap();};read_only(true);let (code,_,err)=e.run(&["speak","Chào.","-o","b.wav","--force"]);assert!(code==1&&err.contains("OUTPUT_FAILED"),"{code} {err}");read_only(false);
 // More chapters than an audiobook holds.
 fs::write(e.at("work/c.txt"),(0..1001).map(|i|format!("# Chương {i}\nChào.\n")).collect::<String>()).unwrap();let (code,_,err)=e.run(&["speak","--file","c.txt","-o","c.m4b"]);assert!(code==5&&err.contains("INVALID_CHAPTERS"),"{code} {err}");
 assert_eq!((e.calls().len(),e.read("b.wav").as_str(),fs::read_dir(e.at("work/shut")).unwrap().count(),e.files().len()),(0,"cũ",0,4));e.json(&["speak","Chào.","-o","shut/a.wav"]);
}
fn every_command_uses_the_engines_chosen_in_the_app(){
 let e=setup(&["vieneu-v3","whisper-small"]);fs::write(e.at("work/a.mp3"),"Xin chào.").unwrap();let python=e.at("res/runtime/python/python.exe");fs::create_dir_all(python.parent().unwrap()).unwrap();fs::copy(std::env::current_exe().unwrap(),&python).unwrap();
 Store::open(&e.data()).unwrap().save_settings(json!({"dictionary":{},"worker_engines":{"tts":"python","stt":"python","download":"python"}})).unwrap();
 e.json(&["speak","Chào.","-o","a.wav"]);e.json(&["transcribe","a.mp3","-o","a.srt"]);e.json(&["models","install","diarization","--accept-license"]);
 let on_python:Vec<String>=fs::read_to_string(python.with_file_name("calls.jsonl")).unwrap().lines().map(|l|serde_json::from_str::<Value>(l).unwrap()["operation"].as_str().unwrap().into()).collect();assert_eq!(on_python,["tts","stt","download"]);
}
fn the_app_and_its_data_are_only_read(){
 let e=setup(&["vieneu-v3"]);let own=e.at("mẫu.wav");fs::write(&own,b"RIFF\0\0\0\0WAVE").unwrap();let second=e.at("mẫu 2.wav");fs::write(&second,"giọng 2").unwrap();
 let app=Store::open(&e.data()).unwrap();let asset=app.import_asset(&own).unwrap();app.save_voice_to_make(json!({"id":"v1","name":"Giọng tôi","kind":"reference","reference_asset_id":asset["id"],"more_asset_ids":[app.import_asset(&second).unwrap()["id"]],"consent":true})).unwrap(); // what is made of both is the app's business, and waits here: until then the CLI reads from the first
 app.save_settings(json!({"dictionary":{"ERP":"i a pi"}})).unwrap();let running=app.enqueue("render",None,json!({})).unwrap();app.claim_next().unwrap();
 // Open, with a running job and changes only in the log. `-shm` is the lock table every reader shares, not data.
 let data=||tree(&e.data()).into_iter().filter(|(p,_)|!p.to_string_lossy().ends_with("-shm")).collect::<Vec<_>>();let speak=|out:&str|{e.json(&["speak","Hệ ERP.","-o",out,"--voice","giọng tôi"]);assert_eq!(e.read(out),"own|1.0|Hệ i a pi.\n");};
 let before=data();assert!(before.iter().any(|(p,b)|p.to_string_lossy().ends_with("-wal")&&!b.is_empty()));speak("a.wav");
 assert_eq!(e.json(&["voices"])["voices"][0],json!({"id":"v1","name":"Giọng tôi","kind":"own","description":null}));assert_eq!(e.json(&["status"])["ready"]["speak"],true);
 assert!(data()==before);assert_eq!(app.job(running["id"].as_str().unwrap()).unwrap()["status"],"running");
 // Closed: not even a file next to the database.
 drop(app);let before=tree(&e.data());assert!(!before.iter().any(|(p,_)|p.to_string_lossy().ends_with("-wal")));speak("b.wav");assert!(tree(&e.data())==before);
}
fn two_at_once_do_not_disturb_each_other_and_a_killed_one_is_cleaned_up(){
 let e=setup(&["vieneu-v3"]);let start=|t:&str,o:&str|e.command(&["speak",t,"-o",o]).spawn().unwrap();
 let mut stuck=start("Xin chờ.","c.wav");e.wait_for_worker();
 let two=[start("Một.","a.wav"),start("Hai.","b.wav")];for c in two{let (code,_,err)=text(c.wait_with_output().unwrap());assert_eq!(code,0,"{err}");}
 assert_eq!((e.read("a.wav").as_str(),e.read("b.wav").as_str()),("-|1.0|Một.\n","-|1.0|Hai.\n"));
 assert!(stuck.try_wait().unwrap().is_none());assert_eq!(e.private(),2,"the running one keeps its folder and lock");
 stuck.kill().unwrap();stuck.wait().unwrap();until(||e.private()==1); // the folder of the killed one, without its lock
 // Its worker went with it, or the folder could not be deleted.
 until(||{e.json(&["speak","Ba.","-o","d.wav","--force"]);e.private()==0});assert_eq!(e.files(),["a.wav","b.wav","d.wav"]);
}
#[cfg(windows)] fn ctrl_break_stops_cleanly(){
 use std::os::windows::process::CommandExt;use windows_sys::Win32::System::Console::{GenerateConsoleCtrlEvent,CTRL_BREAK_EVENT};
 const NEW_PROCESS_GROUP:u32=0x200; // so the event reaches the child alone; Ctrl+C cannot be sent to a group, and both take the same way
 let e=setup(&["vieneu-v3"]);let c=e.command(&["speak","Xin chờ.","-o","a.wav"]).creation_flags(NEW_PROCESS_GROUP).spawn().unwrap();e.wait_for_worker();
 if unsafe{GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT,c.id())}==0{println!("  no console here, skipped");let mut c=c;c.kill().unwrap();return}
 let (code,out,err)=text(c.wait_with_output().unwrap());assert!(code==130&&out.is_empty()&&err.contains("CANCELLED"),"{code} {err}");assert_eq!((e.private(),e.files().len()),(0,0));
}
fn a_model_is_installed_only_with_its_licence_accepted(){
 let e=setup(&["vieneu-v3"]);assert_eq!(e.json(&["models","install","vieneu-v3"]),json!({"id":"vieneu-v3","installed":true,"downloaded":false}));assert!(e.calls().is_empty());
 assert_eq!(e.json(&["models","install","whisper-small","--accept-license"]),json!({"id":"whisper-small","installed":true,"downloaded":true}));
 let list=e.json(&["models"]);let on:Vec<&str>=list["models"].as_array().unwrap().iter().filter(|m|m["installed"]==true).map(|m|m["id"].as_str().unwrap()).collect();assert_eq!(on,["vieneu-v3","whisper-small"]);assert_eq!(e.private(),0);
}
fn a_model_the_app_is_downloading_is_left_to_it(){
 let e=setup(&[]);let app=Store::open(&e.data()).unwrap();let job=app.enqueue("model_download",None,json!({"model_id":"whisper-small"})).unwrap();let install=|id:&str|e.run(&["models","install",id,"--accept-license"]);
 for state in ["queued","running"]{if state=="running"{app.claim_next().unwrap();}let (code,_,err)=install("whisper-small");assert!(code==1&&err.contains("MODEL_BUSY"),"{state}: {code} {err}");}
 assert!(e.calls().is_empty());assert_eq!(install("diarization").0,0);app.finish(job["id"].as_str().unwrap(),json!({})).unwrap();assert_eq!(install("whisper-small").0,0);
}
fn mcp_speaks_both_revisions(){
 let e=setup(&["vieneu-v3"]);let mut m=Mcp::start(&e);
 let r=m.ask(1,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}));assert_eq!((&r["result"]["protocolVersion"],&r["result"]["serverInfo"]["name"]),(&json!("2025-06-18"),&json!("vang")));
 m.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));assert_eq!(m.ask(2,"initialize",json!({"protocolVersion":"1999-01-01"}))["result"]["protocolVersion"],"2025-11-25");assert!(m.ask(3,"ping",json!({}))["result"].is_object());
 let list=m.ask(4,"tools/list",json!({}))["result"]["tools"].clone();assert_eq!(list.as_array().unwrap().iter().map(|t|t["name"].as_str().unwrap()).collect::<Vec<_>>(),["list_voices","speak_to_file","transcribe_file","status"]);assert!(list.as_array().unwrap().iter().all(|t|t["inputSchema"]["type"]=="object"));
 let meta=|v:&str|json!({"io.modelcontextprotocol/protocolVersion":v,"io.modelcontextprotocol/clientCapabilities":{}});
 let r=m.ask(5,"server/discover",json!({"_meta":meta("2026-07-28")}));assert_eq!((&r["result"]["supportedVersions"],&r["result"]["resultType"]),(&json!(["2026-07-28"]),&json!("complete")));
 let r=m.ask(6,"tools/list",json!({"_meta":meta("2026-07-28")}));assert!(r["result"]["tools"]==list&&r["result"]["ttlMs"].is_number()&&r["result"]["cacheScope"]=="public");
 let r=m.ask(7,"tools/list",json!({"_meta":meta("2030-01-01")}));assert_eq!(r["error"],json!({"code":-32022,"message":"Unsupported protocol version","data":{"supported":["2026-07-28"],"requested":"2030-01-01"}}));
 assert_eq!(m.ask(8,"tools/list",json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}))["error"]["code"],-32602);
 assert_eq!(m.ask(9,"resources/list",json!({}))["error"]["code"],-32601);assert_eq!(m.ask(10,"tools/call",json!({"name":"dance"}))["error"]["code"],-32602);
 for (line,code) in [("{nope",-32700),("[]",-32600),(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,-32600),(r#"{"id":1,"method":"ping"}"#,-32600)]{m.raw(line);assert_eq!(m.next()["error"]["code"],code,"{line}");}
 m.raw("");m.send(json!({"jsonrpc":"2.0","id":99,"result":{}}));assert!(m.end().is_empty());
}
fn mcp_runs_the_tools(){
 let e=setup(&["vieneu-v3","whisper-small"]);let (wav,srt)=(e.at("work/a.wav"),e.at("work/a.srt"));let mut m=Mcp::start(&e);
 let r=m.tool(1,"list_voices",json!({}));assert_eq!(r["structuredContent"]["default"],"Hải Đăng");assert_eq!(serde_json::from_str::<Value>(r["content"][0]["text"].as_str().unwrap()).unwrap(),r["structuredContent"]);assert_eq!(m.tool(2,"status",json!({}))["structuredContent"]["ready"]["speak"],true);
 // Progress only goes up and comes before the answer.
 m.send(json!({"jsonrpc":"2.0","id":"s","method":"tools/call","params":{"name":"speak_to_file","arguments":{"text":"Chào.","output_path":wav,"voice":"Trúc Ly","speed":2},"_meta":{"progressToken":"p"}}}));let mut last=0.0;
 let r=loop{let n=m.next();if n["method"]=="notifications/progress"{let p=n["params"]["progress"].as_f64().unwrap();assert!(p>last&&p<=1.0&&n["params"]["progressToken"]=="p"&&n.get("id").is_none());last=p;}else{break n}};
 assert!(last>0.0&&r["id"]=="s"&&r["result"]["isError"]==false&&r["result"]["structuredContent"]["output"]==json!(wav),"{r}");assert_eq!(e.read("a.wav"),"Trúc Ly|2.0|Chào.\n");
 assert_eq!(m.tool(3,"transcribe_file",json!({"input_path":wav,"output_path":srt}))["structuredContent"]["rows"],2);assert!(srt.is_file());
 let calls=e.calls().len();
 for (name,args,why) in [("speak_to_file",json!({"text":"x","output_path":wav}),"OUTPUT_EXISTS"),("speak_to_file",json!({"text":"x","output_path":"b.wav"}),"absolute"),("speak_to_file",json!({"output_path":wav}),"text or input_path"),("speak_to_file",json!({"text":"x"}),"output_path is required"),("speak_to_file",json!({"text":5,"output_path":wav}),"must be a string"),("speak_to_file",json!({"text":"x","output_path":wav,"overwrite":true,"pitch":1}),"unknown argument pitch"),("transcribe_file",json!({"input_path":e.at("work/none.wav"),"output_path":e.at("work/b.srt")}),"INPUT_MISSING"),("status",json!({"x":1}),"unknown argument")]{
  let r=m.tool(4,name,args);assert!(r["isError"]==true&&r["content"][0]["text"].as_str().unwrap().contains(why),"{r}");}
 // Never a network share, however it is spelled: reaching for it alone gives the sign-in away.
 for p in [r"\\127.0.0.1\none\a.wav","//127.0.0.1/none/a.wav",r"\\?\UNC\127.0.0.1\none\a.wav",r"\\.\pipe\a.wav",r"\a.wav","C:a.wav"]{for (name,args) in [("speak_to_file",json!({"text":"x","output_path":p})),("transcribe_file",json!({"input_path":p,"output_path":srt}))]{let r=m.tool(4,name,args);assert!(r["content"][0]["text"].as_str().unwrap().contains("on a drive of this computer"),"{p}: {r}");}}
 assert_eq!(e.calls().len(),calls);m.tool(5,"speak_to_file",json!({"text":"Mới.","output_path":wav,"overwrite":true}));assert_eq!(e.read("a.wav"),"-|1.0|Mới.\n");assert!(m.end().is_empty());assert_eq!(e.private(),0);
}
fn mcp_cancels_a_call_and_stops_when_its_input_ends(){
 let e=setup(&["vieneu-v3"]);let mut m=Mcp::start(&e);let speak=|id:u64,text:&str,out:&str|json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"speak_to_file","arguments":{"text":text,"output_path":e.at("work").join(out)}}});
 let cancel=|id:u64|json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id,"reason":"x"}});
 m.send(speak(1,"Xin chờ.","a.wav"));e.wait_for_worker();m.send(speak(2,"Hai.","b.wav"));m.send(speak(3,"Ba.","c.wav"));m.send(cancel(77));m.send(cancel(2));
 // The server answers while a call runs, and an id in use is refused.
 m.send(speak(1,"x","x.wav"));assert_eq!(m.next()["error"]["code"],-32600);assert!(m.ask(4,"ping",json!({}))["result"].is_object());
 // The first is stopped, the second never started, the third gets its turn: the only answer.
 m.send(cancel(1));let r=m.next();assert_eq!((&r["id"],&r["result"]["isError"]),(&json!(3),&json!(false)),"{r}");assert_eq!(e.files(),["c.wav"]);
 m.send(speak(5,"Xin chờ.","d.wav"));e.wait_for_worker();let t=Instant::now();let r=m.end();assert!(r.len()==1&&r[0]["id"]==5&&stopped(&r[0]),"{r:?}");assert!(t.elapsed()<Duration::from_secs(5));assert_eq!((e.files().len(),e.private()),(1,0));
}
fn stopped(answer:&Value)->bool{answer["result"]["isError"]==true&&answer["result"]["content"][0]["text"].as_str().unwrap().contains("CANCELLED")}
/// A client may write everything at once and close: every call is answered, and what needs a model is not done.
fn mcp_answers_what_was_asked_before_its_input_ended(){
 let e=setup(&["vieneu-v3"]);let call=|id:u64,name:&str,args:Value|json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string();
 let asked=[json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}).to_string(),call(2,"speak_to_file",json!({"text":"Xin chờ.","output_path":e.at("work/a.wav")})),call(3,"status",json!({})),call(4,"list_voices",json!({})),call(5,"transcribe_file",json!({"input_path":e.at("work/a.wav")}))].join("\n")+"\n";
 let (code,out,err)=e.piped(&["mcp"],asked.as_bytes());let mut ids:Vec<u64>=out.lines().map(|l|{let v:Value=serde_json::from_str(l).unwrap();assert!(v["result"].is_object()&&(v["result"]["isError"]==true)==(v["id"]==2||v["id"]==5),"{v}");v["id"].as_u64().unwrap()}).collect();ids.sort();
 assert_eq!((code,ids,e.files().len(),e.private()),(0,vec![1,2,3,4,5],0,0),"{err}");
}
fn mcp_hears_a_cancel_whatever_it_is_doing(){
 let e=setup(&["vieneu-v3","whisper-small"]);let mut m=Mcp::start(&e);let cancel=|id:u64|json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id}});let soon=Duration::from_secs(20);
 let send=|m:&mut Mcp,id:u64,name:&str,args:Value|m.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}));let out=|f:&str|e.at("work").join(f);
 // While the recording is copied. The file is one big hole, which takes no room.
 let hole=fs::File::create(out("a.wav")).unwrap();assert!(Command::new("fsutil").args(["sparse","setflag"]).arg(out("a.wav")).output().unwrap().status.success());hole.set_len(16<<30).unwrap();drop(hole);fs::write(out("b.wav"),"Chào.").unwrap();
 send(&mut m,1,"transcribe_file",json!({"input_path":out("a.wav"),"output_path":out("a.srt")}));until(||e.private()==2);thread::sleep(Duration::from_millis(300));
 let t=Instant::now();m.send(cancel(1));assert!(m.tool(2,"transcribe_file",json!({"input_path":out("b.wav"),"output_path":out("b.srt")}))["isError"]==false&&t.elapsed()<soon,"{:?}",t.elapsed());
 // While a text is prepared: quotes without an end are what the sentence rule is slowest at.
 let quotes="\"".repeat(200_000)+"a";send(&mut m,3,"speak_to_file",json!({"text":quotes,"output_path":out("c.wav")}));thread::sleep(Duration::from_millis(500));
 let t=Instant::now();m.send(cancel(3));assert!(m.tool(4,"speak_to_file",json!({"text":"Chào.","output_path":out("d.wav")}))["isError"]==false&&t.elapsed()<soon,"{:?}",t.elapsed());
 // A line with a hundred thousand spaces is no work at all; the end of the input stops a preparation as well.
 let t=Instant::now();assert!(m.tool(5,"speak_to_file",json!({"text":format!("a{}b"," ".repeat(100_000)),"output_path":out("e.wav")}))["isError"]==false&&t.elapsed()<soon,"{:?}",t.elapsed());
 send(&mut m,6,"speak_to_file",json!({"text":quotes,"output_path":out("c.wav")}));thread::sleep(Duration::from_millis(500));let t=Instant::now();let r=m.end();assert!(r.len()==1&&stopped(&r[0]),"{r:?}");assert!(t.elapsed()<soon,"{:?}",t.elapsed());assert_eq!((e.private(),e.files()),(0,["a.wav","b.srt","b.wav","d.wav","e.wav"].map(String::from).to_vec()));
}
/// A client that no longer reads blocks every answer; the process must not outlive its input for that, nor its worker the process.
fn mcp_ends_with_its_input_even_when_nobody_reads(){
 let e=setup(&["vieneu-v3"]);let mut c=e.command(&["mcp"]).stdin(Stdio::piped()).spawn().unwrap();let mut input=c.stdin.take().unwrap();
 writeln!(input,"{}",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"speak_to_file","arguments":{"text":"Xin chờ.","output_path":e.at("work/a.wav")}}})).unwrap();e.wait_for_worker();
 for id in 2..500{writeln!(input,"{}",json!({"jsonrpc":"2.0","id":id,"method":"tools/list"})).unwrap();}drop(input);
 let t=Instant::now();until(||c.try_wait().unwrap().is_some());assert!(t.elapsed()<Duration::from_secs(20),"{:?}",t.elapsed());until(||fs::remove_file(e.at("res/worker/vang-worker.exe")).is_ok());
}

mod common;
fn main(){
 let exe=std::env::current_exe().unwrap();if ["vang-worker","python"].iter().any(|n|exe.file_stem().unwrap()==*n){return worker(&exe)}
 let filter=std::env::args().skip(1).find(|a|!a.starts_with("--")).unwrap_or_default();
 let tests:&[(&str,fn())]=&[("wrong_arguments_exit_with_2_and_say_why",wrong_arguments_exit_with_2_and_say_why),("a_text_becomes_the_audio_the_app_would_make",a_text_becomes_the_audio_the_app_would_make),("documents_keep_their_chapters",documents_keep_their_chapters),("an_audiobook_gets_its_author_and_cover",an_audiobook_gets_its_author_and_cover),("a_pdf_that_asks_for_too_much_is_refused",a_pdf_that_asks_for_too_much_is_refused),("a_recording_becomes_the_text_the_app_would_save",a_recording_becomes_the_text_the_app_would_save),
  ("an_existing_output_stays_and_a_failure_leaves_nothing",an_existing_output_stays_and_a_failure_leaves_nothing),#[cfg(windows)] ("an_output_that_cannot_be_written_is_refused_before_the_work",an_output_that_cannot_be_written_is_refused_before_the_work),("every_command_uses_the_engines_chosen_in_the_app",every_command_uses_the_engines_chosen_in_the_app),("a_model_the_app_is_downloading_is_left_to_it",a_model_the_app_is_downloading_is_left_to_it),
  ("mcp_answers_what_was_asked_before_its_input_ended",mcp_answers_what_was_asked_before_its_input_ended),("mcp_hears_a_cancel_whatever_it_is_doing",mcp_hears_a_cancel_whatever_it_is_doing),("mcp_ends_with_its_input_even_when_nobody_reads",mcp_ends_with_its_input_even_when_nobody_reads),("the_app_and_its_data_are_only_read",the_app_and_its_data_are_only_read),("two_at_once_do_not_disturb_each_other_and_a_killed_one_is_cleaned_up",two_at_once_do_not_disturb_each_other_and_a_killed_one_is_cleaned_up),
  #[cfg(windows)] ("ctrl_break_stops_cleanly",ctrl_break_stops_cleanly),("a_model_is_installed_only_with_its_licence_accepted",a_model_is_installed_only_with_its_licence_accepted),("mcp_speaks_both_revisions",mcp_speaks_both_revisions),("mcp_runs_the_tools",mcp_runs_the_tools),("mcp_cancels_a_call_and_stops_when_its_input_ends",mcp_cancels_a_call_and_stops_when_its_input_ends)];
 let failed=thread::scope(|s|tests.iter().filter(|(n,_)|n.contains(&filter)).map(|&(n,t)|(n,s.spawn(t))).collect::<Vec<_>>().into_iter().filter_map(|(n,h)|{let ok=h.join().is_ok();println!("test {n} ... {}",if ok{"ok"}else{"FAILED"});(!ok).then_some(n)}).count());
 if failed>0{eprintln!("{failed} failed");std::process::exit(1)}
}
