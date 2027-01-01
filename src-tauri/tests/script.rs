//! The text rules of `vang-cli` against the app's own: every case in fixtures/script.json holds what src/domain.ts answers, and src/script.test.ts
//! checks the same file against domain.ts, so neither side can change alone.
use serde_json::{json,Value};
use vang::script::{self,Chunk,Dictionary,Row};

fn chunks(text:&str,book:bool)->Value{script::chunks(text,book).into_iter().map(|Chunk{speaker,text,chapter,scene}|{let mut c=json!({"speaker":speaker,"text":text});if scene{c["scene"]=json!(true);}if let Some(n)=chapter{c["chapter"]=json!(n);}c}).collect()}

#[test] fn every_text_is_treated_as_in_the_app(){
 let f:Value=serde_json::from_str(include_str!("fixtures/script.json")).unwrap();let dictionary=Dictionary::new(&f["dictionary"]);let mut wrong=Vec::new();
 for c in f["texts"].as_array().unwrap(){let text=c["text"].as_str().unwrap();
  let got=json!({"text":text,"normalized":script::normalize(text,&dictionary),"words":script::has_words(text),"title":script::title_from(text),"chunks":chunks(text,false),"book":chunks(text,true)});
  for (k,v) in c.as_object().unwrap(){if &got[k]!=v{wrong.push(format!("{k} of {text:?}\n app: {v}\n cli: {}",got[k]));}}}
 assert!(wrong.is_empty(),"{} differ:\n{}",wrong.len(),wrong[..wrong.len().min(20)].join("\n"));
}
#[test] fn every_text_rests_as_in_the_app(){
 let f:Value=serde_json::from_str(include_str!("fixtures/script.json")).unwrap();
 for c in f["gaps"].as_array().unwrap(){let got=script::natural_gaps(&script::chunks(c["text"].as_str().unwrap(),false));assert_eq!(json!(got),c["gaps"],"{}",c["text"]);}
}
#[test] fn every_word_is_timed_as_in_the_app(){
 let f:Value=serde_json::from_str(include_str!("fixtures/script.json")).unwrap();
 for c in f["karaoke"].as_array().unwrap(){let heard:Vec<(String,f64)>=c["words"].as_array().unwrap().iter().map(|w|(w["text"].as_str().unwrap().into(),w["start_ms"].as_f64().unwrap())).collect();
  assert_eq!(json!(script::karaoke_parts(c["text"].as_str().unwrap(),&heard,c["from"].as_f64().unwrap(),c["to"].as_f64().unwrap())),c["parts"],"{}",c["text"]);}
}
#[test] fn every_transcript_is_written_as_in_the_app(){
 let f:Value=serde_json::from_str(include_str!("fixtures/script.json")).unwrap();
 for c in f["transcripts"].as_array().unwrap(){let rows:Vec<Row>=c["rows"].as_array().unwrap().iter().map(|r|Row{start_ms:r["start_ms"].as_u64().unwrap(),end_ms:r["end_ms"].as_u64().unwrap(),text:r["text"].as_str().unwrap().into(),speaker:r["speaker"].as_u64()}).collect();
  for k in ["txt","srt","vtt"]{assert_eq!(script::subtitles(&rows,k),c[k].as_str().unwrap(),"{k}");}}
}
#[test] fn a_book_has_a_title_and_its_chapters(){
 let c=|n:&str|(!n.is_empty()).then(||n.to_string());
 assert_eq!(script::audiobook(" Sách ",&[None,None]).unwrap(),(c("Sách"),vec![]));
 assert_eq!(script::audiobook("Sách",&[None,c("Một"),None,c(" Hai ")]).unwrap().1,[(0,"P0".into()),(1,"Một".into()),(3,"Hai".into())]);
 let long=script::audiobook("",&[c(&"ế".repeat(300))]).unwrap();assert_eq!((long.0,long.1[0].1.len()),(None,510));
 assert!(script::audiobook("Sách",&vec![c("x");1001]).unwrap_err().starts_with("INVALID_CHAPTERS"));
}
